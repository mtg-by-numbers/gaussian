//! A cast whose cost is not the printed mana cost does not pose the printed
//! hybrid or Phyrexian pips (CR 708.4: a face-down spell costs {3}; CR 118.9:
//! an explicit flashback cost replaces the mana cost). Issue #1632.
//!
//! Invented cards: a creature printed `{B/G}` that may be cast face down, and
//! a creature printed `{B/G}` with a flashback of `{2}`, not at its own cost.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Env, Flow, FrameKind, StoreRng};
use gx_prog::casting::{Casting, flag};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{FlexPip, Spell, Timing};
use gx_state::event::{Event, EventKind as K, emit::cast_as, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
const MORPH: u16 = 2;
const FLASH: u16 = 3;
const FLEX_BG: [FlexPip; 1] = [FlexPip::hybrid(2, 4)];
const FLASHBACK: u8 = 8;

struct Guide {
    ret: [Op; 2],
    back: [Casting; 1],
}

impl Guide {
    fn spell(&self, routine: u16) -> Spell<'_> {
        Spell {
            cost: [0; 8],
            timing: Timing::Sorcery,
            ops: &self.ret,
            regs: 1,
            routine,
            ..Spell::EMPTY
        }
    }
}

impl Program for Guide {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: if card == FILL { 0 } else { CREATURE },
            power: 2,
            toughness: 2,
            name: u32::from(card) + 1,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        matches!(card, MORPH | FLASH).then(|| self.spell(200 + card))
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        matches!(r, 202 | 203).then(|| self.spell(r))
    }
    fn has_face_down_cast(&self, card: u16) -> bool {
        card == MORPH
    }
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        if card == FLASH { &self.back } else { &[] }
    }
    fn has_flex_pips(&self) -> bool {
        true
    }
    fn flex_pips(&self, card: u16, _: u8) -> &[FlexPip] {
        if card == MORPH || card == FLASH {
            &FLEX_BG
        } else {
            &[]
        }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    guide: Guide,
}

impl World {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let guide = Guide {
            ret,
            back: [Casting {
                flags: flag::FLASHBACK,
                pips: [0, 0, 0, 0, 0, 0, 0, 2],
                ..Default::default()
            }],
        };
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            guide,
        };
        w.g.set_rng(&Xoshiro256::from_seed(5));
        let deck = [FILL; 20];
        let decks: [&[u16]; 4] = [&deck; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: false }).unwrap();
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.guide, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn put(&mut self, slot: u32, card: u16, seat: u8, z: u8) -> ObjRef {
        let to = pack_dest(z, Pos::Bottom);
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot, to, Cause::Create)
                .with_b(u32::from(card) | u32::from(seat) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[usize::from(o.slot)].set_controller(seat);
        o
    }

    fn generic(&mut self, seat: u8, n: u8) {
        let key = mana::key(0, 5, mana::GENERIC);
        let b = self.with(|cx| cx.batch().unwrap());
        self.with(|cx| {
            cx.emit_with(
                &Event::new(K::AddMana, b)
                    .with_seat(seat)
                    .with_c(mana::word(key, n)),
                &[],
            )
            .unwrap()
        });
    }

    /// Begins the cast and runs its frame to the end; whether the spell is on the
    /// stack with no flex-pip decision posed on the way.
    fn cast_runs_through(&mut self, seat: u8, slot: u16, mode: u8) -> bool {
        let arg = cast::operand(slot, 0, mode);
        self.with(|cx| {
            cast::begin(cx, seat, arg).unwrap();
            while let Some(top) = cx.top().filter(|f| f.kind == FrameKind::Cast) {
                if !matches!(cast::run(cx, top).unwrap(), Flow::Continue) {
                    return false;
                }
            }
            true
        }) && self.g.zones[zone::stack(4) as usize].len == 1
    }
}

/// CR 708.4, 601.2b: casting face down costs {3}; the printed `{B/G}` is not
/// announced and not added to it.
#[test]
fn a_face_down_cast_poses_no_printed_hybrid_pip() {
    let mut w = World::new();
    let slot = w.put(300, MORPH, 1, zone::hand(1)).slot;
    w.generic(1, 3);
    assert!(w.cast_runs_through(1, slot, cast_as::FACE_DOWN));
}

/// CR 118.9, 702.34a: a flashback cost that is not the printed cost replaces
/// the mana cost, so the printed `{B/G}` is neither announced nor added.
#[test]
fn an_explicit_flashback_cost_poses_no_printed_hybrid_pip() {
    let mut w = World::new();
    let slot = w.put(310, FLASH, 1, zone::graveyard(1)).slot;
    w.generic(1, 2);
    assert!(w.cast_runs_through(1, slot, FLASHBACK));
}
