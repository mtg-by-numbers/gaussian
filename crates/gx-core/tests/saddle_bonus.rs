//! A creature that "crews Vehicles as though its power were 2 greater" has that
//! bonus for crew only (CR 702.122a), not for saddle (CR 702.171a): the same 1/1
//! reaches a crew 3 leg and falls short of a saddle 3 leg. Every run is armed:
//! zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Env, Outcome, StoreRng, activate, step};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg};
use gx_prog::spell_legs;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter as PFilter, Op as POp, Part, Program, Rel, Static, layer};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// A 0/4 Vehicle with crew 3 (power 0, so it adds nothing to the other leg).
const CREWED: u16 = 1;
/// A 0/4 Mount with saddle 3.
const SADDLED: u16 = 2;
/// A 1/1 whose own static makes it crew as though its power were 2 greater.
const PILOT: u16 = 3;
/// A plain 1/1.
const PLAIN: u16 = 4;
const FILLER: u16 = 5;
const R_CREW: u16 = 100;
const R_SADDLE: u16 = 101;
const R_RULE: u16 = 7;
/// The rules part's argument: the crew-bonus bit (128) in the signature's spare
/// byte, which starts at bit 4 of the part's `arg` (`ch_flag::RULE_SPARE_SHIFT`).
const CREW_BONUS_ARG: u64 = 128 << 4;

const fn power_leg(kind: u8) -> [Leg; 1] {
    [Leg {
        kind,
        n: 3,
        filter: Filter::ANY,
    }]
}
const CREW_LEG: [Leg; 1] = power_leg(leg::TAP_POWER);
const SADDLE_LEG: [Leg; 1] = power_leg(spell_legs::TAP_POWER_SADDLE);
const PILOT_STATIC: [Static; 1] = [Static {
    routine: R_RULE,
    parts: 1,
    zones: 0,
}];

struct Book {
    ops: [Op; 3],
}

impl Book {
    fn ability(&self, routine: u16) -> Option<Ability<'_>> {
        let costs: &[Leg] = match routine {
            R_CREW => &CREW_LEG,
            R_SADDLE => &SADDLE_LEG,
            _ => return None,
        };
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                ops: &self.ops,
                consts: &[],
                timing: Timing::Instant,
                routine,
                regs: 1,
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let (types, power) = match card {
            CREWED | SADDLED => (ARTIFACT | CREATURE, 0),
            PILOT | PLAIN => (CREATURE, 1),
            _ => return Face::default(),
        };
        Face {
            types,
            power,
            toughness: 4,
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        if card == PILOT { &PILOT_STATIC } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == R_RULE && i == 0).then_some(Part {
            ext: 0,
            layer: layer::RULES,
            op: POp::Rule,
            arg: CREW_BONUS_ARG,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: PFilter {
                self_only: true,
                types_any: 0,
                ctl: Rel::Any,
                other: false,
                attached: false,
            },
        })
    }
    fn has_rules(&self) -> bool {
        true
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        match (card, i) {
            (CREWED, 0) => self.ability(R_CREW),
            (SADDLED, 0) => self.ability(R_SADDLE),
            _ => None,
        }
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        self.ability(routine)
    }
}

struct NoLog;
impl FullLog for NoLog {
    fn append(&mut self, _: &Event) {}
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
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
        let mut ops = [Op::ZERO; 3];
        assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut ops).unwrap();
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book { ops },
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 2] = [&[FILLER; 20]; 2];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        let mut log = NoLog;
        let mut cx = Ctx::<J, NoLog, St, StoreRng>::new(&mut *w.g, &mut *w.d, &mut log, &mut env);
        let setup = Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        game::start(&mut cx, &setup).unwrap();
        w
    }

    fn put(&mut self, card: u16) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .unwrap() as u16;
        let ev = Event::new(K::ZoneMove, 0)
            .with_a(u32::from(slot))
            .with_b(u32::from(card))
            .with_c(pack_dest(zone::battlefield(4), Pos::Top))
            .with_cause(Cause::Create as u8);
        gx_state::event::emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut NoLog, &ev, &[]).unwrap()
    }

    /// Whether the ability `i` of `o` is activatable now, for seat 0.
    fn offered(&mut self, o: ObjRef, i: u8) -> bool {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = NoLog;
        let mut cx =
            Ctx::<J, NoLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        activate::activatable(&mut cx, 0, o.slot, i, false)
    }

    fn start(&mut self) {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let out = step::<J, NoLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env);
        assert!(matches!(out, Ok(Outcome::Decision(_))));
    }
}

/// CR 702.122a, 702.171a: the 1/1 with the bonus counts 3 for crew 3 and 1 for
/// saddle 3; a plain 1/1 counts 1 for both.
#[test]
fn the_crew_bonus_is_not_counted_for_saddle() {
    let mut w = World::new();
    let crewed = w.put(CREWED);
    let saddled = w.put(SADDLED);
    w.start();

    let guard = gx_alloc::check::arm();
    let plain = w.put(PLAIN);
    assert!(!w.offered(crewed, 0), "a plain 1/1 is short of crew 3");
    assert!(!w.offered(saddled, 0), "a plain 1/1 is short of saddle 3");
    let _ = plain;

    let _pilot = w.put(PILOT);
    assert!(w.offered(crewed, 0), "1 + 2 reaches crew 3 beside the 1/1");
    assert!(
        !w.offered(saddled, 0),
        "the bonus is crew's alone: 1 + 1 is short of saddle 3"
    );
    let _more = w.put(PLAIN);
    assert!(w.offered(saddled, 0), "three 1/1s reach saddle 3");
    drop(guard);
}
