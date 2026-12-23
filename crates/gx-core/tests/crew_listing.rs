//! A listing walks the crew candidates once for all its crew abilities
//! (CR 702.122a, 602.2b), and answers each as it would alone. Every run is
//! armed: zero allocations.

gx_alloc::install!();

use core::cell::Cell;

use gx_compile::layout::types::{ARTIFACT, CREATURE};
use gx_core::control::{Ctx, Env, StoreRng, activate};
use gx_core::legal::{Sink, class, code};
use gx_prog::filter::{Clause, Filter, patch, sig};
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg};
use gx_state::event::{
    DerivedRegions, EmitDerived, EmitStore, Event, EventKind as K, Regions, RegionsRef, emit,
};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::{Buffer, Facts, Parts, Source, View, ViewId};

/// `derived`, counting the reads of its views: a candidate walk reads them for
/// each permanent it tests.
struct Counting {
    inner: n4::Derived,
    views: Cell<u32>,
}

impl EmitDerived for Counting {
    const ZERO: Self = Self {
        inner: n4::Derived::ZERO,
        views: Cell::new(0),
    };
    fn regions(&mut self) -> DerivedRegions<'_> {
        self.inner.regions()
    }
}

impl Buffer for Counting {
    fn parts(&mut self) -> Parts<'_> {
        self.inner.parts()
    }
    fn view(&self) -> View<'_> {
        self.views.set(self.views.get() + 1);
        self.inner.view()
    }
    fn fresh_mask(&self) -> u32 {
        self.inner.fresh_mask()
    }
}

/// The store, counting how often it is borrowed.
struct Store {
    inner: n4::Store,
    borrows: u32,
}

impl EmitStore for Store {
    type Derived = Counting;
    type Marks = <n4::Store as EmitStore>::Marks;
    const SLOTS: usize = n4::S;
    fn regions(&mut self) -> Regions<'_, Self::Marks> {
        self.borrows += 1;
        self.inner.regions()
    }
    fn regions_ref(&self) -> RegionsRef<'_> {
        self.inner.regions_ref()
    }
}

impl Source for Store {
    fn facts(&self) -> Facts<'_> {
        self.inner.facts()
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

/// A 1/1 creature.
const ONE: u16 = 1;
/// A 2/2 creature.
const TWO: u16 = 2;
/// A creature of power -1, which adds nothing (CR 107.1b).
const LOW: u16 = 3;
/// A vehicle that is no creature, crew 3.
const HULL: u16 = 4;
/// A 2/2 artifact creature with crew 3: a candidate of every other crew cost,
/// never of its own (CR 702.122a "other").
const CREWED: u16 = 5;
/// Crew 3 whose filter passes artifact creatures alone.
const PICKY: u16 = 6;

const fn creature(types: u16) -> Filter {
    let bits = (types as u128) << sig::TYPES;
    let mut f = Filter::ANY;
    f.clauses[0] = Clause {
        mask: bits,
        want: bits,
        patch: patch::CTRL_EQ,
    };
    f.n = 1;
    f
}

const fn crew(types: u16) -> [Leg; 1] {
    [Leg {
        kind: leg::TAP_POWER,
        n: 3,
        filter: creature(types),
    }]
}

const CREW: [Leg; 1] = crew(CREATURE);
const CREW_PICKY: [Leg; 1] = crew(ARTIFACT | CREATURE);

struct Book;

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let (types, power) = match card {
            ONE => (CREATURE, 1),
            TWO => (CREATURE, 2),
            LOW => (CREATURE, -1),
            CREWED => (ARTIFACT | CREATURE, 2),
            _ => (ARTIFACT, 0),
        };
        Face {
            types,
            power,
            toughness: 2,
            ..Face::default()
        }
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let costs: &[Leg] = match (card, i) {
            (HULL | CREWED, 0) => &CREW,
            (PICKY, 0) => &CREW_PICKY,
            _ => return None,
        };
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                timing: Timing::Instant,
                routine: 100 + card,
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        })
    }
}

struct World {
    g: Box<Store>,
    d: Box<Counting>,
    x: Box<Scratch>,
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(Store {
                inner: n4::Store::EMPTY,
                borrows: 0,
            }),
            d: Box::new(Counting::ZERO),
            x: Box::new(Scratch::ZERO),
        };
        let setup = Event::new(K::GameSetup, 1)
            .with_c(4)
            .with_b(40)
            .with_seat(0);
        w.emit(&setup);
        w
    }

    fn emit(&mut self, ev: &Event) -> ObjRef {
        emit::<NoJournal, _, _>(&mut *self.g, &mut *self.d, &mut NoLog, ev, &[]).unwrap()
    }

    fn put(&mut self, seat: u8, card: u16) -> ObjRef {
        let free = &self.g.inner.free;
        let slot = (0..n4::S).find(|&i| zone::bit(free, i)).unwrap() as u32;
        self.emit(
            &Event::new(K::ZoneMove, 0)
                .with_a(slot)
                .with_b(u32::from(card) | (u32::from(seat) << 24))
                .with_c(pack_dest(zone::battlefield(4), Pos::Top))
                .with_cause(Cause::Create as u8),
        )
    }

    fn with<R>(
        &mut self,
        f: impl FnOnce(&mut Ctx<'_, '_, NoJournal, dyn FullLog, Store, StoreRng>) -> R,
    ) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &Book, &mut *self.x);
        let mut log = NoLog;
        f(&mut Ctx::new(
            &mut *self.g,
            &mut *self.d,
            &mut log,
            &mut env,
        ))
    }

    /// Seat 0's activations as one listing gives them, and the view reads it
    /// took with every view fresh.
    fn listed(&mut self) -> (Vec<u32>, u32) {
        let mut out = [0u32; 64];
        self.with(|cx| cx.pull(ViewId::SbaCand).unwrap());
        self.d.views.set(0);
        let armed = gx_alloc::check::arm();
        let n = self.with(|cx| {
            let mut sink = Sink::all(&mut out);
            activate::list(cx, 0, class::ACTIVATE, &mut sink);
            sink.count() as usize
        });
        assert_eq!(armed.disarm(), 0);
        (out[..n].to_vec(), self.d.views.get())
    }

    /// The same list with each ability asked alone, sharing nothing.
    fn alone(&mut self, of: &[ObjRef]) -> Vec<u32> {
        let offered =
            |o: &ObjRef| self.with(|cx| activate::activatable(cx, 0, o.slot, 0, false));
        let mut v: Vec<u32> = of.iter().copied().filter(offered).map(act).collect();
        v.sort_unstable();
        v
    }
}

fn act(o: ObjRef) -> u32 {
    code(class::ACTIVATE, activate::operand(o.slot, 0))
}

/// CR 702.122a: what a crew cost may tap is the same for every vehicle but for
/// the vehicle itself, so twelve more of them read the board no more than a
/// few words each, not each creature again.
#[test]
fn more_vehicles_walk_the_board_no_more_often() {
    let reads = |hulls: usize| {
        let mut w = World::new();
        for _ in 0..30 {
            w.put(0, LOW);
        }
        for _ in 0..hulls {
            w.put(0, HULL);
        }
        let (list, reads) = w.listed();
        assert!(list.is_empty(), "thirty creatures of power -1 crew nothing");
        reads
    };
    let (one, many) = (reads(1), reads(13));
    assert!(one >= 30, "the first vehicle tests every creature: {one}");
    assert!(
        many - one < 12 * 10,
        "twelve more vehicles cost {} view reads",
        many - one
    );
}

/// CR 702.122a, 107.1b: each vehicle's answer in the shared walk is the one it
/// gets alone: its own power never counts for it, other seats' creatures and
/// tapped ones count for nobody, and a vehicle with another filter is not
/// answered from the first one's candidates.
#[test]
fn a_shared_walk_answers_each_vehicle_as_alone() {
    // Own creatures, another seat's, how many of the first are tapped, and how
    // many of the five vehicles can be crewed, also with the first one tapped.
    type Board = (&'static [u16], &'static [u16], usize, [usize; 2]);
    let boards: [Board; 8] = [
        (&[], &[TWO, TWO], 0, [3, 0]),
        (&[ONE], &[], 0, [5, 3]),
        (&[TWO, TWO], &[], 1, [5, 3]),
        (&[ONE], &[], 1, [3, 0]),
        (&[LOW], &[], 0, [3, 0]),
        (&[LOW, ONE], &[], 0, [5, 3]),
        (&[TWO, ONE], &[LOW], 2, [3, 0]),
        (&[TWO, ONE, TWO], &[], 0, [5, 4]),
    ];
    for (k, (own, other, tapped, can)) in boards.into_iter().enumerate() {
        for (hull_tapped, want) in can.into_iter().enumerate() {
            let mut w = World::new();
            let mine: Vec<ObjRef> = own.iter().map(|&c| w.put(0, c)).collect();
            for &c in other {
                w.put(1, c);
            }
            let hulls = [CREWED, HULL, PICKY, CREWED, HULL].map(|c| w.put(0, c));
            for o in mine.iter().take(tapped).chain(hulls.iter().take(hull_tapped)) {
                w.emit(&Event::tap(0, o.to_u32()));
            }
            let (list, _) = w.listed();
            assert_eq!(list, w.alone(&hulls), "board {k}, {hull_tapped}");
            assert_eq!(list.len(), want, "board {k}, {hull_tapped}");
        }
    }
}

/// CR 602.2b: a permanent that cannot pay the cost is turned away by the walk
/// alone; it borrows neither the store nor the view again.
#[test]
fn a_permanent_that_cannot_pay_borrows_nothing() {
    let reads = |others: usize| {
        let mut w = World::new();
        w.put(0, HULL);
        for _ in 0..others {
            w.put(1, TWO);
        }
        w.with(|cx| cx.pull(ViewId::SbaCand).unwrap());
        (w.g.borrows, w.d.views) = (0, Cell::new(0));
        assert!(w.listed().0.is_empty());
        (w.g.borrows, w.d.views.get())
    };
    assert_eq!(reads(4), reads(44), "forty more creatures of another seat");
}
