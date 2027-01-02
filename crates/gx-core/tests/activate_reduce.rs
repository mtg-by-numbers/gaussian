//! "This ability costs {1} less to activate for each other artifact you
//! control" (`leg::MANA_CHANGE`, CR 601.2f, 118.7) through the activation
//! listing: the count is the activator's own phased-in artifacts, never the
//! source and never an opponent's, so only the seat with enough of its own
//! pays the reduced total. Every run is armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, LAND};
use gx_core::control::activate;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Env, StoreRng};
use gx_core::legal::{Sink, class, code};
use gx_prog::filter::{Atom, Clause, Filter, MAX_WORDS, SUBTYPE_CELLS, Subtypes, atom, cmp, patch};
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
/// A plain artifact whose activation costs `{5}`: unpayable from the pool
/// alone, so listing it fills the listing's potential cache.
const WEIGHT: u16 = 4;
/// A non-artifact permanent with `{T}`: add `{1}` — a mana source, so the
/// potential can outgrow the pool.
const STONE: u16 = 5;
/// A land whose `{5}, {T}` ability costs `{1}` less for each creature with
/// subtype `VAMPIRE` its activator controls.
const MANOR: u16 = 6;
/// A creature with subtype `VAMPIRE`.
const VAMP_CARD: u16 = 7;

const VAMPIRE: u16 = 1;

const R_ENGINE: u16 = 100;
const R_WEIGHT: u16 = 101;
const R_STONE: u16 = 102;
const R_MANOR: u16 = 103;

const DECK: [u16; 20] = [FILLER; 20];

/// Permanents its controller controls with subtype `VAMPIRE`, as `gx-compile` lowers them.
fn vampire_filter() -> Filter {
    let mut f = Filter::ANY;
    f.clauses[0].patch = patch::CTRL_EQ;
    f.n = 1;
    f.atoms[0] = Atom {
        kind: atom::SUBTYPE,
        cmp: cmp::EQ,
        value: VAMPIRE as i16,
        clauses: 1,
    };
    f.atoms_n = 1;
    f.with_reads()
}

/// Artifacts other than the source: the `SOURCE` atom (`NE`) and the card
/// type, as the compile step lowers "another artifact".
fn other_artifact() -> Filter {
    let mut f = Filter::ANY;
    let ty = u128::from(ARTIFACT) << gx_prog::filter::sig::TYPES;
    f.clauses[0] = Clause {
        mask: ty,
        want: ty,
        patch: patch::CTRL_EQ,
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
    /// The routine, and behind its end the count of the filter in the ability's words.
    ops: [Op; 4],
    others: [u32; MAX_WORDS],
    vampires: [u32; MAX_WORDS],
    legs: [Leg; 1],
    stone: [Op; 3],
}

impl Book {
    fn new() -> Self {
        let mut ops = [Op::ZERO; 4];
        gx_prog::op::assemble("GAIN_LIFE ctx.controller, #1\nRET\nCOUNT r0, #0", &mut ops).unwrap();
        let mut stone = [Op::ZERO; 3];
        gx_prog::op::assemble("ADD_MANA ctx.controller, k0\nRET", &mut stone).unwrap();
        let words = |f: Filter| {
            let mut out = [0; MAX_WORDS];
            f.encode(&mut out);
            out
        };
        Self {
            ops,
            others: words(other_artifact()),
            vampires: words(vampire_filter()),
            legs: [Leg {
                kind: leg::MANA_CHANGE,
                n: 2,
                filter: Filter::ANY,
            }],
            stone,
        }
    }

    fn engine(&self) -> Ability<'_> {
        let mut cost: Pips = [0; 8];
        cost[gx_prog::spell::GENERIC] = 3;
        Ability {
            any_player: false,
            cost,
            tap: false,
            mana: false,
            effect: Spell {
                ops: &self.ops,
                consts: &self.others,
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

    /// `{5}` to activate and no cost part: a listing walks the potential for
    /// it (the pool alone cannot pay) and caches it.
    fn unpayable(&self) -> Ability<'_> {
        let mut cost: Pips = [0; 8];
        cost[gx_prog::spell::GENERIC] = 5;
        Ability {
            any_player: false,
            cost,
            tap: false,
            mana: false,
            effect: Spell {
                ops: &self.ops,
                consts: &[],
                timing: Timing::Instant,
                routine: R_WEIGHT,
                regs: 1,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        }
    }

    /// `{T}`: add `{1}` (CR 605.1a): the seat's potential grows by one
    /// generic per source.
    fn source(&self) -> Ability<'_> {
        Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: gx_prog::spell::mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.stone,
                consts: &[],
                timing: Timing::Instant,
                routine: R_STONE,
                regs: 1,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        }
    }
    /// `{5}, {T}` reduced by `{1}` for each permanent with subtype `VAMPIRE`
    /// the activator controls (CR 601.2f, 118.7, 602.2b).
    fn manor(&self) -> Ability<'_> {
        let mut cost: Pips = [0; 8];
        cost[gx_prog::spell::GENERIC] = 5;
        Ability {
            any_player: false,
            cost,
            tap: true,
            mana: false,
            effect: Spell {
                ops: &self.ops,
                consts: &self.vampires,
                timing: Timing::Instant,
                routine: R_MANOR,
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
        let types = match card {
            ENGINE | GEAR | WEIGHT => ARTIFACT,
            MANOR => LAND,
            VAMP_CARD => CREATURE,
            _ => 0,
        };
        Face {
            types,
            ..Face::default()
        }
    }
    fn subtypes(&self, card: u16, _: u8) -> Subtypes {
        let mut out = [0u16; SUBTYPE_CELLS];
        if card == VAMP_CARD {
            out[0] = VAMPIRE;
        }
        out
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
        match card {
            ENGINE if i == 0 => Some(self.engine()),
            WEIGHT if i == 0 => Some(self.unpayable()),
            STONE if i == 0 => Some(self.source()),
            MANOR if i == 0 => Some(self.manor()),
            _ => None,
        }
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        match routine {
            R_ENGINE => Some(self.engine()),
            R_WEIGHT => Some(self.unpayable()),
            R_STONE => Some(self.source()),
            R_MANOR => Some(self.manor()),
            _ => None,
        }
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

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = NoLog;
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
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

    /// `activate::list` for `seat`'s activations, armed.
    fn listed(&mut self, seat: u8) -> Vec<u32> {
        let mut out = [0u32; 256];
        let armed = gx_alloc::check::arm();
        let n = self.with(|cx| {
            let mut sink = Sink::all(&mut out);
            activate::list(cx, seat, class::ACTIVATE, &mut sink);
            sink.count() as usize
        });
        assert_eq!(armed.disarm(), 0, "the listing allocated");
        out[..n].to_vec()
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

/// CR 601.2f, 118.7 through the listing's cached potential: a reduction is
/// counted before an ability is ruled out, so an activation whose full cost
/// the potential cannot pay is still offered when the reduced total it can.
/// The listing here has already cached a potential (an unpayable `{5}`
/// activation of an earlier permanent), so the reduction must survive the
/// listing's prefilter, which compares the printed cost.
#[test]
fn a_reduction_survives_the_listings_cached_potential() {
    let mut w = World::new();
    // Slot order is the listing order: the `{5}` artifact first, so its walk
    // caches the potential, then the engine.
    let weight = w.put(0, WEIGHT);
    let engine = w.put(0, ENGINE);
    w.put(0, GEAR);
    w.put(0, GEAR);
    w.put(0, STONE);
    w.put(0, STONE);
    // The pool pays nothing; two sources add two generic, which pays the
    // reduced `{3 - 3}` but not the printed `{3}`.
    let listed = w.listed(0);
    assert!(
        !listed.contains(&code(class::ACTIVATE, activate::operand(weight.slot, 0))),
        "the {{5}} activation is not offered"
    );
    assert!(
        listed.contains(&code(class::ACTIVATE, activate::operand(engine.slot, 0))),
        "three other artifacts take all three generic off, which two sources pay"
    );
}

/// CR 601.2f, 118.7, 602.2b: a `{5}, {T}` activation reduced by `{1}` for
/// each permanent with a creature subtype the activator controls is not
/// offered with `{4}` when only an opponent controls that subtype, and is
/// offered with `{4}` once the activator controls one.
#[test]
fn a_subtype_reduction_lowers_the_locked_activation_cost() {
    let mut w = World::new();
    let manor = w.put(0, MANOR);
    w.put(1, VAMP_CARD);
    w.add_generic(0, 4);
    assert!(
        !w.offered(0, manor, 0),
        "an opponent's creature of the subtype does not reduce the cost"
    );
    w.put(0, VAMP_CARD);
    assert!(
        w.offered(0, manor, 0),
        "one controlled creature of the subtype lowers {{5}} to {{4}}"
    );
}
