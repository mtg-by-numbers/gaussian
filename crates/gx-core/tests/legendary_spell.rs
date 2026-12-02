//! Legendary instants and sorceries require controlling a phased-in legendary
//! creature or legendary planeswalker, both from hand and via flashback
//! (CR 205.4e, 702.26b, 702.34a).
//!
//! Invented cards:
//! - "Stub Oath": legendary sorcery costing `{0}` with flashback `{0}`.
//! - "Stub Spark": legendary instant costing `{0}` with flashback `{0}`.
//! - "Stub Bear": plain 2/2 creature.
//! - "Stub Crown": legendary artifact (not a creature or planeswalker).
//! - "Stub King": legendary 3/3 creature.
//! - "Stub Seer": legendary planeswalker.
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, INSTANT, PLANESWALKER, SORCERY};
use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{Sink, class, code};
use gx_prog::casting::{Casting, flag};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Timing};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::sba_cand::ty::LEGENDARY;

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
const OATH: u16 = 2;
const SPARK: u16 = 3;
const BEAR: u16 = 4;
const CROWN: u16 = 5;
const KING: u16 = 6;
const SEER: u16 = 7;

const FLASHBACK: u8 = 8;

struct Book {
    ret: [Op; 2],
    flash: [Casting; 1],
}

impl Book {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        Self {
            ret,
            flash: [Casting {
                flags: flag::FLASHBACK,
                pips: [0; 8],
                ..Default::default()
            }],
        }
    }

    fn spell_of(&self, card: u16) -> Option<Spell<'_>> {
        let timing = match card {
            OATH => Timing::Sorcery,
            SPARK => Timing::Instant,
            _ => return None,
        };
        Some(Spell {
            cost: [0; 8],
            timing,
            ops: &self.ret,
            regs: 1,
            routine: 100 + card,
            ..Spell::EMPTY
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let (types, supertypes) = match card {
            OATH => (SORCERY, LEGENDARY),
            SPARK => (INSTANT, LEGENDARY),
            BEAR => (CREATURE, 0),
            CROWN => (ARTIFACT, LEGENDARY),
            KING => (CREATURE, LEGENDARY),
            SEER => (PLANESWALKER, LEGENDARY),
            _ => (0, 0),
        };
        Face {
            name: u32::from(card) + 1,
            types,
            supertypes,
            power: if types & CREATURE != 0 { 2 } else { 0 },
            toughness: if types & CREATURE != 0 { 2 } else { 0 },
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
        self.spell_of(card)
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell_of(r.checked_sub(100)?)
    }
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        match card {
            OATH | SPARK => &self.flash,
            _ => &[],
        }
    }
}

const DECK: [u16; 20] = [FILL; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

fn flash_code(slot: u16) -> u32 {
    code(class::CAST, cast::operand(slot, 0, FLASHBACK))
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("expected decision, got {other:?}"),
    }
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(205));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: true }).unwrap();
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

    fn em(&mut self, ev: impl FnOnce(u16) -> Event) -> ObjRef {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            cx.emit_with(&ev(b), &[]).unwrap()
        })
    }

    fn put(&mut self, slot: u32, card: u16, seat: u8, z: u8) -> ObjRef {
        let to = pack_dest(z, Pos::Bottom);
        let o = self.em(|b| {
            Event::zone_move(b, slot, to, Cause::Create)
                .with_b(u32::from(card) | u32::from(seat) << 24)
        });
        self.g.slots[usize::from(o.slot)].set_controller(seat);
        o
    }

    fn casts(&mut self, seat: u8) -> Vec<u32> {
        let mut out = [0u32; 16];
        let armed = gx_alloc::check::arm();
        let n = self.with(|cx| {
            let mut sink = Sink::all(&mut out);
            cast::list(cx, seat, &mut sink);
            sink.count() as usize
        });
        assert_eq!(armed.disarm(), 0);
        out[..n].to_vec()
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }

    fn until_main_priority(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority
                && self.g.turn_plan.cursor == gx_core::control::step::id::MAIN1
            {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no main1 priority reached");
    }
}

/// CR 205.4e + 702.34a: flashback of a legendary sorcery or instant requires
/// a phased-in legendary creature or legendary planeswalker controlled by the
/// caster.
#[test]
fn flashback_legendary_spell_requires_controlled_legend() {
    let mut w = World::new();
    let d = w.until_main_priority();
    let s = d.seat;
    let opp = (s + 1) % 4;
    let bf = zone::battlefield(4);
    let gy = zone::graveyard(usize::from(s));

    let oath = w.put(400, OATH, s, gy);
    let spark = w.put(401, SPARK, s, gy);

    // No legendary creature or planeswalker: plain creature, legendary artifact,
    // and opponent's legendary creature do not satisfy CR 205.4e.
    w.put(410, BEAR, s, bf);
    w.put(411, CROWN, s, bf);
    w.put(412, KING, opp, bf);
    assert!(
        w.casts(s).is_empty(),
        "CR 205.4e: flashback of legendary spells requires a controlled legendary creature or planeswalker"
    );

    // Controlled legendary planeswalker unlocks both legendary spells.
    let seer = w.put(413, SEER, s, bf);
    assert_eq!(
        w.casts(s),
        vec![flash_code(oath.slot), flash_code(spark.slot)]
    );

    // Phasing out that planeswalker locks them again (CR 702.26b).
    w.em(|b| Event::new(K::PhaseOut, b).with_a(seer.to_u32()));
    assert!(
        w.casts(s).is_empty(),
        "CR 205.4e + 702.26b: phased-out legendary planeswalker does not satisfy the restriction"
    );

    // Controlled legendary creature unlocks them again.
    let king = w.put(414, KING, s, bf);
    assert_eq!(
        w.casts(s),
        vec![flash_code(oath.slot), flash_code(spark.slot)]
    );

    // Moving the legendary creature to the graveyard locks them again.
    let to_gy = pack_dest(gy, Pos::Top);
    w.em(|b| Event::zone_move(b, king.to_u32(), to_gy, Cause::Destroy));
    assert!(w.casts(s).is_empty());
}
