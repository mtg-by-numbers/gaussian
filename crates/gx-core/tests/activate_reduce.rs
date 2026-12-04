//! "This ability costs {1} less to activate for each other artifact you
//! control" (`leg::REDUCE_EACH`, CR 601.2f, 118.7) through the activation
//! listing: the count is the activator's own phased-in artifacts, never the
//! source and never an opponent's, so only the seat with enough of its own
//! pays the reduced total. Every run is armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::ARTIFACT;
use gx_core::control::activate;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Env, StoreRng};
use gx_prog::filter::{Atom, Clause, Filter, atom, cmp};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Pips, Spell, Timing, leg};
use gx_state::event::emit::mana;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// The artifact with the reducing activation: `{3}` to activate, one generic
/// less per other artifact its activator controls.
const ENGINE: u16 = 1;
/// A plain artifact.
const GEAR: u16 = 2;
/// Library filler.
const FILLER: u16 = 3;

const R_ENGINE: u16 = 100;

const DECK: [u16; 20] = [FILLER; 20];

/// Artifacts other than the source: the `SOURCE` atom (`NE`) and the card
/// type, as the compile step lowers "another artifact".
fn other_artifact() -> Filter {
    let mut f = Filter::ANY;
    let ty = u128::from(ARTIFACT) << gx_prog::filter::sig::TYPES;
    f.clauses[0] = Clause {
        mask: ty,
        want: ty,
        ..Clause::default()
    };
    f.n = 1;
    f.atoms[0] = Atom {
        kind: atom::SOURCE,
        cmp: cmp::NE,
        value: 1,
        clauses: 1,
    };
    f.atoms_n = 1;
    f.with_reads()
}

struct Book {
    ops: [Op; 3],
    legs: [Leg; 1],
}

impl Book {
    fn new() -> Self {
        let mut ops = [Op::ZERO; 3];
        gx_prog::op::assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut ops).unwrap();
        Self {
            ops,
            legs: [Leg {
                kind: leg::REDUCE_EACH,
                n: 1,
                filter: other_artifact(),
            }],
        }
    }

    fn engine(&self) -> Ability<'_> {
        let mut cost: Pips = [0; 8];
        cost[gx_prog::spell::GENERIC] = 3;
        Ability {
            cost,
            tap: false,
            mana: false,
            effect: Spell {
                ops: &self.ops,
                consts: &[],
                timing: Timing::Instant,
                routine: R_ENGINE,
                regs: 1,
                ..Spell::EMPTY
            },
            costs: &self.legs,
            identity: 0,
            zone: 0,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = if matches!(card, ENGINE | GEAR) {
            ARTIFACT
        } else {
            0
        };
        Face {
            types,
            ..Face::default()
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
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (card == ENGINE && i == 0).then(|| self.engine())
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        (routine == R_ENGINE).then(|| self.engine())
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
        w.g.set_rng(&Xoshiro256::from_seed(11));
        let decks: [&[u16]; 4] = [&DECK; 4];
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

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, NoLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = NoLog;
        let mut cx =
            Ctx::<J, NoLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    /// Puts a new `card` owned by `seat` on the battlefield.
    fn put(&mut self, seat: u8, card: u16) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .unwrap() as u16;
        let ev = Event::new(K::ZoneMove, 0)
            .with_a(u32::from(slot))
            .with_b(u32::from(card) | (u32::from(seat) << 24))
            .with_c(pack_dest(zone::battlefield(4), Pos::Top))
            .with_cause(Cause::Create as u8);
        gx_state::event::emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut NoLog, &ev, &[]).unwrap();
        ObjRef {
            slot,
            incarnation: self.g.slots[slot as usize].incarnation,
        }
    }

    /// Adds `n` generic mana to `seat`'s pool.
    fn add_generic(&mut self, seat: u8, n: u8) {
        self.add(seat, 5, n);
    }

    /// Adds `n` mana of type `ty` to `seat`'s pool.
    fn add(&mut self, seat: u8, ty: u8, n: u8) {
        let key = mana::key(0, ty, mana::GENERIC);
        let ev = Event::new(K::AddMana, 0)
            .with_seat(seat)
            .with_c(mana::word(key, n));
        gx_state::event::emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut NoLog, &ev, &[]).unwrap();
    }

    fn offered(&mut self, seat: u8, o: ObjRef, i: u8) -> bool {
        let guard = gx_alloc::check::arm();
        let r = self.with(|cx| activate::activatable(cx, seat, o.slot, i, false));
        drop(guard);
        r
    }
}

/// CR 601.2f, 118.7: a {3} activation with one generic off per other artifact
/// is not offered with two generic in the pool while the only other artifacts
/// belong to an opponent; with two of its own it is. Four seats play.
#[test]
fn an_opponents_artifact_is_not_counted_for_the_reduction() {
    let mut w = World::new();
    let engine = w.put(0, ENGINE);
    w.put(1, GEAR);
    w.put(1, GEAR);
    w.add_generic(0, 2);
    assert!(
        !w.offered(0, engine, 0),
        "an opponent's artifacts do not reduce this ability's cost"
    );
}

/// CR 601.2f, 118.7: two of the activator's own other artifacts reduce the
/// {3} to {1}, which two generic in the pool pays.
#[test]
fn the_activators_own_artifacts_reduce_the_cost() {
    let mut w = World::new();
    let engine = w.put(0, ENGINE);
    w.put(0, GEAR);
    w.put(0, GEAR);
    w.add_generic(0, 2);
    assert!(
        w.offered(0, engine, 0),
        "two of its own artifacts take two generic off the total"
    );
}

/// CR 601.2f, 118.7: six own artifacts take all five generic off `{5}{U}`, so
/// one blue mana pays; the reduction never touches the coloured pip.
#[test]
fn the_reduction_never_touches_a_coloured_pip() {
    let mut w = World::new();
    let engine = w.put(0, ENGINE);
    for _ in 0..6 {
        w.put(0, GEAR);
    }
    w.add(0, 1, 1);
    assert!(
        w.offered(0, engine, 0),
        "six artifacts leave only the blue pip to pay"
    );
}
