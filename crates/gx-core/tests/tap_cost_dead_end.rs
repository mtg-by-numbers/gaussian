//! A listed activation whose costs cannot be paid together is a dead end
//! (CR 601.2f-h, 602.2b): `{1}` plus tapping an untapped creature is not
//! offered when the only creature is also the only mana source, since paying
//! the `{1}` taps it and the tap cost is then short. Every run is armed:
//! zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE};
use gx_core::control::activate;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, Env, Outcome, StoreRng, step};
use gx_prog::filter::{Atom, Filter, atom, cmp};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg, mana_bit};
use gx_state::event::EventKind as K;
use gx_state::event::{Event, mana};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// The source: an artifact with `{1}`, tap an untapped creature you control.
const WELL: u16 = 1;
/// A creature with `{T}`: add `{R}`.
const BIRD: u16 = 2;
/// An artifact with `{T}`: add `{R}`.
const STONE: u16 = 3;
const FILLER: u16 = 6;
const R_WELL: u16 = 100;
const R_MANA: u16 = 101;
const RED: u32 = mana::word(mana::key(0, 3, mana::GENERIC), 1);
const CONSTS: [u32; 1] = [RED];
const DECK: [u16; 20] = [FILLER; 20];

/// CR 602.2b: one untapped creature the activator controls.
const LEG_TAP_CREATURE: [Leg; 1] = [Leg {
    kind: leg::TAP_UNTAPPED,
    n: 1,
    filter: Filter {
        atoms: [
            Atom {
                kind: atom::TYPE_ANY,
                cmp: cmp::EQ,
                value: CREATURE as i16,
                clauses: 0,
            },
            Atom {
                kind: 0,
                cmp: 0,
                value: 0,
                clauses: 0,
            },
            Atom {
                kind: 0,
                cmp: 0,
                value: 0,
                clauses: 0,
            },
            Atom {
                kind: 0,
                cmp: 0,
                value: 0,
                clauses: 0,
            },
        ],
        atoms_n: 1,
        ..Filter::ANY
    },
}];

struct Book {
    gain1: [Op; 3],
    add: [Op; 3],
}

impl Book {
    fn new() -> Self {
        let mut gain1 = [Op::ZERO; 3];
        assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut gain1).unwrap();
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        Self { gain1, add }
    }

    fn by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        match routine {
            R_WELL => Some(Ability {
                any_player: false,
                cost: [0, 0, 0, 0, 0, 0, 0, 1],
                tap: false,
                mana: false,
                effect: Spell {
                    ops: &self.gain1,
                    consts: &[],
                    timing: Timing::Instant,
                    routine,
                    regs: 1,
                    ..Spell::EMPTY
                },
                costs: &LEG_TAP_CREATURE,
                identity: 0,
                zone: 0,
            }),
            R_MANA => Some(Ability {
                any_player: false,
                cost: [0; 8],
                tap: true,
                mana: mana_bit(false, true, false, false),
                effect: Spell {
                    ops: &self.add,
                    consts: &CONSTS,
                    routine,
                    ..Spell::EMPTY
                },
                costs: &[],
                identity: 0,
                zone: 0,
            }),
            _ => None,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            BIRD => Face {
                types: CREATURE,
                power: 1,
                toughness: 1,
                ..Face::default()
            },
            WELL | STONE => Face {
                types: ARTIFACT,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, _: u16, _: u8) -> Option<Spell<'_>> {
        None
    }
    fn spell_by_routine(&self, _: u16) -> Option<Spell<'_>> {
        None
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let r = match (card, i) {
            (WELL, 0) => R_WELL,
            (BIRD | STONE, 0) => R_MANA,
            _ => return None,
        };
        self.by_routine(r)
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        self.by_routine(routine)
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
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 2] = [&DECK; 2];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .unwrap();
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = NoLog;
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn put(&mut self, seat: u8, z: u8, card: u16) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .unwrap() as u16;
        let ev = Event::new(K::ZoneMove, 0)
            .with_a(u32::from(slot))
            .with_b(u32::from(card) | (u32::from(seat) << 24))
            .with_c(pack_dest(z, Pos::Top))
            .with_cause(Cause::Create as u8);
        gx_state::event::emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut NoLog, &ev, &[]).unwrap()
    }

    fn step(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match step::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env)
            .unwrap()
        {
            Outcome::Decision(dec) => dec,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn offered(&mut self, o: ObjRef, i: u8) -> bool {
        self.with(|cx| activate::activatable(cx, 0, o.slot, i, false))
    }
}

/// CR 601.2f-h, 602.2b: the only creature is the only mana source, so paying
/// `{1}` taps it and leaves the tap cost short: the activation is not offered.
/// A second creature, or a source that is no creature, makes it payable.
#[test]
fn a_sole_creature_mana_source_cannot_pay_both_costs() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let well = w.put(0, bf, WELL);
    let _bird = w.put(0, bf, BIRD);
    let _dec = w.step();

    let guard = gx_alloc::check::arm();
    assert!(
        !w.offered(well, 0),
        "the creature cannot both make the mana and be tapped"
    );

    let _other = w.put(0, bf, BIRD);
    assert!(w.offered(well, 0), "a second creature pays the tap");

    drop(guard);
}

/// The same with a non-creature mana source: offered.
#[test]
fn a_separate_mana_source_pays_the_mana() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let well = w.put(0, bf, WELL);
    let _bird = w.put(0, bf, BIRD);
    let _dec = w.step();

    let guard = gx_alloc::check::arm();
    assert!(!w.offered(well, 0));
    let _stone = w.put(0, bf, STONE);
    assert!(
        w.offered(well, 0),
        "the stone pays the generic, the creature taps"
    );
    drop(guard);
}
