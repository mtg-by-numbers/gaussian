//! One alternative cost per spell (CR 118.9a): a flashback cast (CR 702.34a)
//! and a face-down cast (CR 702.37c, 708.4) are each an alternative cost, so
//! the alternative-cost question (CR 601.2b) is not posed on them. Issue #1899.
//!
//! Invented cards, each with an alternative-cost record (`{W}` and tap one
//! creature) beside its other way to cast:
//!
//! - "Stub Back": a spell with a flashback record costing `{2}`.
//! - "Stub Morph": a creature that may be cast face down.
//! - "Stub Plain": a spell with only the alternative-cost record.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Env, Flow, FrameKind, StoreRng};
use gx_prog::casting::{Casting, flag};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Leg, Pips, Spell, Timing, leg};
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
const BACK: u16 = 2;
const MORPH: u16 = 3;
const PLAIN: u16 = 4;
const BEAR: u16 = 5;
const FLASHBACK: u8 = 8;
const TWO: Pips = [0, 0, 0, 0, 0, 0, 0, 2];
const WHITE: Pips = [1, 0, 0, 0, 0, 0, 0, 0];

struct Book {
    ret: [Op; 2],
    back: [Casting; 2],
    plain: [Casting; 1],
}

impl Book {
    fn alt() -> Casting {
        Casting {
            flags: flag::ALTERNATIVE,
            pips: WHITE,
            alt: Leg {
                kind: leg::TAP_UNTAPPED,
                n: 1,
                filter: Filter::ANY,
            },
            ..Default::default()
        }
    }
    fn spell(&self, routine: u16) -> Spell<'_> {
        Spell {
            cost: TWO,
            timing: Timing::Sorcery,
            ops: &self.ret,
            regs: 1,
            routine,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: if matches!(card, MORPH | BEAR) {
                CREATURE
            } else {
                0
            },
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
        matches!(card, BACK | MORPH | PLAIN).then(|| self.spell(200 + card))
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        matches!(r, 202..=204).then(|| self.spell(r))
    }
    fn has_face_down_cast(&self, card: u16) -> bool {
        card == MORPH
    }
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        match card {
            BACK => &self.back,
            MORPH => &self.back[1..],
            PLAIN => &self.plain,
            _ => &[],
        }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let book = Book {
            ret,
            back: [
                Casting {
                    flags: flag::FLASHBACK,
                    pips: TWO,
                    ..Default::default()
                },
                Book::alt(),
            ],
            plain: [Book::alt()],
        };
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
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
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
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
        self.units(seat, 5, n);
    }

    /// `n` units of mana type `ty` (0 white, 5 colourless) in `seat`'s pool.
    fn units(&mut self, seat: u8, ty: u8, n: u8) {
        let key = mana::key(0, ty, mana::GENERIC);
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

    /// Begins the cast of `slot` in `mode` and runs its frame; `true` when it
    /// reaches the stack with no decision posed on the way (so no alternative
    /// cost question, CR 601.2b).
    fn cast_without_question(&mut self, seat: u8, slot: u16, mode: u8) -> bool {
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

    fn tapped(&self, o: ObjRef) -> bool {
        self.g.slots[usize::from(o.slot)].status & zone::status::TAPPED != 0
    }

    fn alt_designated(&self, slot: u16) -> bool {
        gx_state::facts::get(self.g.facts[usize::from(slot)], gx_state::facts::ALT) != 0
    }
}

/// CR 118.9a, 702.34a: a flashback cast pays the flashback cost only. The
/// alternative-cost question is not posed, nothing is tapped and no
/// alternative cost is designated.
#[test]
fn a_flashback_cast_is_not_asked_for_another_alternative_cost() {
    let mut w = World::new();
    let bear = w.put(310, BEAR, 1, zone::battlefield(4));
    let slot = w.put(300, BACK, 1, zone::graveyard(1)).slot;
    w.generic(1, 2);
    assert!(w.cast_without_question(1, slot, FLASHBACK));
    assert!(!w.tapped(bear), "no creature tapped");
    assert!(!w.alt_designated(slot), "no alternative cost designated");
}

/// CR 118.9a, 702.37c, 708.4: a face-down cast pays `{3}` only, with no
/// alternative-cost question, no tap and no designation.
#[test]
fn a_face_down_cast_is_not_asked_for_another_alternative_cost() {
    let mut w = World::new();
    let bear = w.put(310, BEAR, 1, zone::battlefield(4));
    let slot = w.put(300, MORPH, 1, zone::hand(1)).slot;
    w.generic(1, 3);
    assert!(w.cast_without_question(1, slot, cast_as::FACE_DOWN));
    assert!(!w.tapped(bear), "no creature tapped");
    assert!(!w.alt_designated(slot), "no alternative cost designated");
}

/// Guard (passes before the fix too): a cast from hand of a face with an
/// alternative-cost record still poses the question while both costs can be
/// paid (CR 601.2b, 601.2f); answering 1 paying the alternative is
/// `alternative_cost.rs`.
#[test]
fn a_hand_cast_is_still_asked() {
    let mut w = World::new();
    w.put(310, BEAR, 1, zone::battlefield(4));
    let slot = w.put(300, PLAIN, 1, zone::hand(1)).slot;
    w.generic(1, 2);
    w.units(1, 0, 1);
    assert!(!w.cast_without_question(1, slot, 0));
}

/// CR 601.2b, 601.2f: the alternative ({W} and tap a creature) cannot be
/// paid from a pool with no {W}, so only the printed {2} is a way to pay and
/// the cast poses no question.
#[test]
fn a_hand_cast_with_an_unpayable_alternative_is_not_asked() {
    let mut w = World::new();
    w.put(310, BEAR, 1, zone::battlefield(4));
    let slot = w.put(300, PLAIN, 1, zone::hand(1)).slot;
    w.generic(1, 2);
    assert!(w.cast_without_question(1, slot, 0));
}
