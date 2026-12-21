//! Candidate scans (`candidates` and `first_candidate`) pull `ViewId::Chars`
//! at most once per scan and produce the exact same candidates and order as a
//! per-slot `target::legal` reference loop (issue #484, second half; CR 115.1,
//! 115.5, 601.2c, 702.11, 702.26b). Every run is armed: zero allocations.

gx_alloc::install!();

use core::cell::Cell;

use gx_compile::layout::types;
use gx_core::control::cast::candidates::{candidates, first_candidate};
use gx_core::control::{Ctx, Env, StoreRng};
use gx_core::exec::zone_code;
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::target;
use gx_prog::filter::Filter;
use gx_prog::spell::Target;
use gx_state::event::{
    DerivedRegions, EmitDerived, EmitStore, Event, EventKind as K, Regions, RegionsRef, emit,
};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::chars;
use gx_view::derive::{self, Buffer, Facts, Parts, Source, View, ViewId};

type J = Full;

const CARD_PLAIN: u16 = 1;
const CARD_HEX: u16 = 2;
const CARD_RELIC: u16 = 3;
const CARD_BOLT: u16 = 4;

struct CountingDerived {
    inner: n4::Derived,
    fresh_checks: Cell<u32>,
}

impl CountingDerived {
    fn reset_checks(&self) {
        self.fresh_checks.set(0);
    }

    fn checks(&self) -> u32 {
        self.fresh_checks.get()
    }
}

impl EmitDerived for CountingDerived {
    const ZERO: Self = Self {
        inner: n4::Derived::ZERO,
        fresh_checks: Cell::new(0),
    };

    fn regions(&mut self) -> DerivedRegions<'_> {
        self.inner.regions()
    }
}

impl Buffer for CountingDerived {
    fn parts(&mut self) -> Parts<'_> {
        self.inner.parts()
    }

    fn view(&self) -> View<'_> {
        self.inner.view()
    }

    fn fresh_mask(&self) -> u32 {
        self.fresh_checks.set(self.fresh_checks.get() + 1);
        self.inner.fresh_mask()
    }
}

struct CountingStore {
    inner: n4::Store,
    /// Borrows of the store's regions: a scan makes one for each slot it looks at.
    looks: u32,
}

impl CountingStore {
    const EMPTY: Self = Self {
        inner: n4::Store::EMPTY,
        looks: 0,
    };
}

impl EmitStore for CountingStore {
    type Derived = CountingDerived;
    type Marks = <n4::Store as EmitStore>::Marks;
    const SLOTS: usize = n4::S;

    fn regions(&mut self) -> Regions<'_, Self::Marks> {
        self.looks += 1;
        self.inner.regions()
    }

    fn regions_ref(&self) -> RegionsRef<'_> {
        self.inner.regions_ref()
    }
}

impl Source for CountingStore {
    fn facts(&self) -> Facts<'_> {
        self.inner.facts()
    }
}

struct NullLog;
impl FullLog for NullLog {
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

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            CARD_PLAIN => Face {
                types: types::CREATURE,
                power: 2,
                toughness: 2,
                ..Face::default()
            },
            CARD_HEX => Face {
                types: types::CREATURE,
                keywords: chars::kw::HEXPROOF,
                power: 2,
                toughness: 2,
                ..Face::default()
            },
            CARD_RELIC => Face {
                types: types::ARTIFACT,
                ..Face::default()
            },
            _ => Face {
                types: types::INSTANT,
                colours: 1 << 3,
                ..Face::default()
            },
        }
    }

    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }

    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
}

struct World {
    g: Box<CountingStore>,
    d: Box<CountingDerived>,
    scratch: Box<Scratch>,
    next_slot: u16,
}

impl World {
    fn new() -> Self {
        let mut g = Box::new(CountingStore::EMPTY);
        let mut d = Box::new(CountingDerived::ZERO);
        let scratch = Box::new(Scratch::ZERO);
        let mut log = NullLog;
        let setup = Event::new(K::GameSetup, 1)
            .with_c(4)
            .with_b(40)
            .with_seat(0);
        emit::<J, _, _>(&mut *g, &mut *d, &mut log, &setup, &[]).unwrap();
        Self {
            g,
            d,
            scratch,
            next_slot: 0,
        }
    }

    fn place_in(&mut self, dest: u8, owner: u8, card: u16) -> ObjRef {
        let slot = self.next_slot;
        self.next_slot += 1;
        let mut log = NullLog;
        {
            let mut r = self.g.regions();
            r.slots[usize::from(slot)].card = card;
            r.slots[usize::from(slot)].set_owner(owner);
            r.slots[usize::from(slot)].set_controller(owner);
            r.slots[usize::from(slot)].incarnation = 1;
            r.parts()
                .move_slot(slot, zone::NONE, zone::hand(usize::from(owner)), Pos::Top)
                .unwrap();
        }
        let in_hand = ObjRef {
            slot,
            incarnation: self.g.regions().slots[usize::from(slot)].incarnation,
        };
        if dest == zone::hand(usize::from(owner)) {
            return in_hand;
        }
        let enter = Event::new(K::ZoneMove, 1)
            .with_a(in_hand.to_u32())
            .with_c(pack_dest(dest, Pos::Top))
            .with_cause(Cause::Effect as u8);
        emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut log, &enter, &[]).unwrap();
        ObjRef {
            slot,
            incarnation: self.g.regions().slots[usize::from(slot)].incarnation,
        }
    }

    fn put_bf(&mut self, owner: u8, card: u16) -> ObjRef {
        self.place_in(zone::battlefield(4), owner, card)
    }

    fn put_phased_out(&mut self, owner: u8, card: u16) -> ObjRef {
        let o = self.put_bf(owner, card);
        self.g.inner.slots[usize::from(o.slot)].status |= zone::status::PHASED_OUT;
        o
    }

    fn put_gy(&mut self, owner: u8, card: u16) -> ObjRef {
        self.place_in(zone::graveyard(usize::from(owner)), owner, card)
    }
}

struct List {
    items: [u32; 32],
    len: usize,
}

impl List {
    const EMPTY: Self = Self {
        items: [0; 32],
        len: 0,
    };

    fn push(&mut self, v: u32) {
        self.items[self.len] = v;
        self.len += 1;
    }

    fn as_slice(&self) -> &[u32] {
        &self.items[..self.len]
    }
}

fn reference_scan(w: &mut World, spec: &Target, me: u16, by: u8) -> List {
    let prog = Prog;
    let mut log = NullLog;
    let mut srng = StoreRng;
    let mut env = Env::new(&mut srng, &prog, &mut *w.scratch);
    let mut cx = Ctx::<J, _, _, _>::new(&mut *w.g, &mut *w.d, &mut log, &mut env);
    let mut out = List::EMPTY;
    let high = cx.g.facts().slot_high;
    for i in 0..high {
        if i as u16 == me {
            continue;
        }
        let inc = cx.g.regions().slots[i].incarnation;
        if inc == 0 {
            continue;
        }
        let r = ObjRef {
            slot: i as u16,
            incarnation: inc,
        };
        if target::legal(&mut cx, spec, r.to_u32(), (by, 0), 0).unwrap() {
            out.push(OBJECT_BASE + i as u32);
        }
    }
    out
}

fn run_candidates(w: &mut World, spec: &Target, me: u16, by: u8) -> (List, u32, u32, u32) {
    let prog = Prog;
    let mut log = NullLog;
    let mut srng = StoreRng;
    let g_before = derive::view_generation(&*w.d, ViewId::Chars);
    w.d.reset_checks();
    let mut out = List::EMPTY;
    let armed = gx_alloc::check::arm();
    {
        let mut env = Env::new(&mut srng, &prog, &mut *w.scratch);
        let mut cx = Ctx::<J, _, _, _>::new(&mut *w.g, &mut *w.d, &mut log, &mut env);
        candidates(&mut cx, spec, me, (by, 0), |c| {
            out.push(c);
            true
        })
        .unwrap();
    }
    assert_eq!(armed.disarm(), 0);
    let g_after = derive::view_generation(&*w.d, ViewId::Chars);
    let checks = w.d.checks();
    (out, g_before, g_after, checks)
}

fn run_first(w: &mut World, spec: &Target, me: u16, by: u8) -> (Option<u32>, u32, u32, u32) {
    let prog = Prog;
    let mut log = NullLog;
    let mut srng = StoreRng;
    let g_before = derive::view_generation(&*w.d, ViewId::Chars);
    w.d.reset_checks();
    let armed = gx_alloc::check::arm();
    let got = {
        let mut env = Env::new(&mut srng, &prog, &mut *w.scratch);
        let mut cx = Ctx::<J, _, _, _>::new(&mut *w.g, &mut *w.d, &mut log, &mut env);
        first_candidate(&mut cx, spec, me, (by, 0)).unwrap()
    };
    assert_eq!(armed.disarm(), 0);
    let g_after = derive::view_generation(&*w.d, ViewId::Chars);
    let checks = w.d.checks();
    (got, g_before, g_after, checks)
}

const CREATURE_ON_BF: Target = Target {
    zones: 1 << zone_code::BATTLEFIELD,
    types: types::CREATURE,
    players: false,
    filter: Filter::ANY,
    gift_only: false,
    kicked_only: false,
    unkicked_only: false,
};

const CREATURE_BF_OR_GY: Target = Target {
    zones: (1 << zone_code::BATTLEFIELD) | (1 << zone_code::GRAVEYARD),
    types: types::CREATURE,
    players: false,
    filter: Filter::ANY,
    gift_only: false,
    kicked_only: false,
    unkicked_only: false,
};

/// Board 1 (no legal slot): non-creature permanents, opponent hexproof
/// creatures, and phased-out creatures. Both scans return empty / `None`
/// and pull `Chars` at most once.
#[test]
fn board_no_legal_slot_matches_reference_and_pulls_once() {
    let mut w = World::new();
    w.put_bf(0, CARD_RELIC);
    w.put_bf(1, CARD_RELIC);
    w.put_bf(1, CARD_HEX);
    w.put_bf(2, CARD_HEX);
    w.put_phased_out(0, CARD_PLAIN);
    w.put_phased_out(3, CARD_PLAIN);

    // First scan starts with stale Chars: at most 1 refresh (2 fresh_mask checks: Ctx::pull + derive::pull).
    let (got_first, g0, g1, first_checks_stale) = run_first(&mut w, &CREATURE_ON_BF, u16::MAX, 0);
    assert_eq!(got_first, None);
    assert_ne!(g1, g0, "first scan refreshed stale Chars");
    assert!(
        first_checks_stale <= 2,
        "first_candidate pulled Chars more than once on stale board: {first_checks_stale} fresh_mask checks"
    );

    // Second scan on fresh Chars: view_generation unchanged, at most 1 fresh_mask check.
    let (got_first2, g1b, g2, first_checks_fresh) = run_first(&mut w, &CREATURE_ON_BF, u16::MAX, 0);
    assert_eq!(got_first2, None);
    assert_eq!(g2, g1b, "Chars generation unchanged on fresh scan");
    assert!(
        first_checks_fresh <= 1,
        "first_candidate pulled Chars more than once on fresh board: {first_checks_fresh} fresh_mask checks"
    );

    let (got_all, g2b, g3, cand_checks_fresh) =
        run_candidates(&mut w, &CREATURE_ON_BF, u16::MAX, 0);
    let expected = reference_scan(&mut w, &CREATURE_ON_BF, u16::MAX, 0);
    assert_eq!(got_all.as_slice(), expected.as_slice());
    assert!(got_all.as_slice().is_empty());
    assert_eq!(g3, g2b, "Chars generation unchanged across candidates scan");
    assert!(
        cand_checks_fresh <= 1,
        "candidates pulled Chars more than once on fresh board: {cand_checks_fresh} fresh_mask checks"
    );
}

/// Board 2 (one legal slot): clutter of artifacts, opponent hexproof, and
/// phased-out creatures before and after a single legal target.
#[test]
fn board_one_legal_slot_matches_reference_and_pulls_once() {
    let mut w = World::new();
    w.put_bf(0, CARD_RELIC);
    w.put_bf(1, CARD_HEX);
    w.put_phased_out(2, CARD_PLAIN);
    w.put_bf(3, CARD_RELIC);
    let legal_obj = w.put_bf(2, CARD_PLAIN);
    w.put_bf(2, CARD_HEX);
    w.put_phased_out(1, CARD_PLAIN);
    w.put_bf(0, CARD_RELIC);

    let (got_all, g0, g1, cand_checks_stale) = run_candidates(&mut w, &CREATURE_ON_BF, u16::MAX, 0);
    assert_ne!(g1, g0, "candidates refreshed stale Chars once");
    assert!(
        cand_checks_stale <= 2,
        "candidates pulled Chars more than once on stale board: {cand_checks_stale} fresh_mask checks"
    );

    let expected = reference_scan(&mut w, &CREATURE_ON_BF, u16::MAX, 0);
    assert_eq!(
        expected.as_slice(),
        &[OBJECT_BASE + u32::from(legal_obj.slot)]
    );
    assert_eq!(got_all.as_slice(), expected.as_slice());

    let (got_first, g1b, g2, first_checks_fresh) = run_first(&mut w, &CREATURE_ON_BF, u16::MAX, 0);
    assert_eq!(got_first, Some(OBJECT_BASE + u32::from(legal_obj.slot)));
    assert_eq!(g2, g1b, "Chars generation unchanged across first_candidate");
    assert!(
        first_checks_fresh <= 1,
        "first_candidate pulled Chars more than once: {first_checks_fresh} fresh_mask checks"
    );
}

/// Board 3 (many legal slots, including own hexproof, opponent hexproof,
/// phased-out, non-creatures, and multi-zone graveyard cards): exact match in
/// code and order for both single-zone and multi-zone specs, at most one pull.
#[test]
fn board_many_legal_slots_matches_reference_and_pulls_once() {
    let mut w = World::new();
    w.put_bf(1, CARD_HEX);
    w.put_phased_out(0, CARD_PLAIN);
    let c0 = w.put_bf(0, CARD_HEX); // own hexproof: legal for seat 0, illegal for seat 1
    w.put_bf(2, CARD_RELIC);
    let c1 = w.put_bf(1, CARD_PLAIN);
    let c2 = w.put_bf(2, CARD_PLAIN);
    w.put_phased_out(3, CARD_PLAIN);
    w.put_bf(3, CARD_HEX);
    let c3 = w.put_bf(3, CARD_PLAIN);
    let gy0 = w.put_gy(0, CARD_PLAIN);
    w.put_gy(1, CARD_BOLT);
    let gy1 = w.put_gy(2, CARD_HEX); // hexproof inactive in graveyard (CR 113.6)

    // Single-zone scan for seat 0 from stale Chars.
    let (got_all_0, g0, g1, checks_stale_0) = run_candidates(&mut w, &CREATURE_ON_BF, u16::MAX, 0);
    let exp_0 = reference_scan(&mut w, &CREATURE_ON_BF, u16::MAX, 0);
    assert_eq!(
        exp_0.as_slice(),
        &[
            OBJECT_BASE + u32::from(c0.slot),
            OBJECT_BASE + u32::from(c1.slot),
            OBJECT_BASE + u32::from(c2.slot),
            OBJECT_BASE + u32::from(c3.slot),
        ]
    );
    assert_eq!(got_all_0.as_slice(), exp_0.as_slice());
    assert_ne!(g1, g0);
    assert!(
        checks_stale_0 <= 2,
        "candidates pulled Chars more than once on stale board: {checks_stale_0} fresh_mask checks"
    );

    let (got_first_0, g1b, g2, first_checks_0) = run_first(&mut w, &CREATURE_ON_BF, u16::MAX, 0);
    // `first_candidate` walks the single-shared-zone segment (Pos::Top puts c3 first).
    assert_eq!(got_first_0, Some(OBJECT_BASE + u32::from(c3.slot)));
    assert!(exp_0.as_slice().contains(&got_first_0.unwrap()));
    assert_eq!(g2, g1b);
    assert!(
        first_checks_0 <= 1,
        "first_candidate pulled Chars more than once: {first_checks_0} fresh_mask checks"
    );

    // Seat 1 sees seat 0's hexproof creature as illegal, and seat 1's own hexproof (slot 0) as legal.
    let (got_all_1, g2b, g3, checks_fresh_1) = run_candidates(&mut w, &CREATURE_ON_BF, u16::MAX, 1);
    let exp_1 = reference_scan(&mut w, &CREATURE_ON_BF, u16::MAX, 1);
    assert_eq!(got_all_1.as_slice(), exp_1.as_slice());
    assert_eq!(g3, g2b);
    assert!(
        checks_fresh_1 <= 1,
        "candidates pulled Chars more than once on fresh board: {checks_fresh_1} fresh_mask checks"
    );

    // Multi-zone scan (battlefield | graveyard): hits first_candidate's fallback and candidates' multi-zone path.
    let (got_multi, g3b, g4, checks_multi) =
        run_candidates(&mut w, &CREATURE_BF_OR_GY, u16::MAX, 0);
    let exp_multi = reference_scan(&mut w, &CREATURE_BF_OR_GY, u16::MAX, 0);
    assert_eq!(
        exp_multi.as_slice(),
        &[
            OBJECT_BASE + u32::from(c0.slot),
            OBJECT_BASE + u32::from(c1.slot),
            OBJECT_BASE + u32::from(c2.slot),
            OBJECT_BASE + u32::from(c3.slot),
            OBJECT_BASE + u32::from(gy0.slot),
            OBJECT_BASE + u32::from(gy1.slot),
        ]
    );
    assert_eq!(got_multi.as_slice(), exp_multi.as_slice());
    assert_eq!(g4, g3b);
    assert!(
        checks_multi <= 1,
        "multi-zone candidates pulled Chars more than once: {checks_multi} fresh_mask checks"
    );

    let (got_first_multi, g4b, g5, checks_first_multi) =
        run_first(&mut w, &CREATURE_BF_OR_GY, u16::MAX, 0);
    assert_eq!(got_first_multi, Some(exp_multi.as_slice()[0]));
    assert_eq!(g5, g4b);
    assert!(
        checks_first_multi <= 1,
        "multi-zone first_candidate pulled Chars more than once: {checks_first_multi} fresh_mask checks"
    );

    // Excluding self (`me = c0.slot`) skips c0, keeps order, and still pulls Chars at most once.
    let (got_excl, g5b, g6, checks_excl) = run_candidates(&mut w, &CREATURE_ON_BF, c0.slot, 0);
    let exp_excl = reference_scan(&mut w, &CREATURE_ON_BF, c0.slot, 0);
    assert_eq!(got_excl.as_slice(), exp_excl.as_slice());
    assert_eq!(got_excl.as_slice()[0], OBJECT_BASE + u32::from(c1.slot));
    assert_eq!(g6, g5b);
    assert!(
        checks_excl <= 1,
        "candidates with source pulled Chars more than once: {checks_excl} fresh_mask checks"
    );

    let (got_first_excl, g6b, g7, checks_first_excl) =
        run_first(&mut w, &CREATURE_ON_BF, c0.slot, 0);
    assert_eq!(got_first_excl, Some(OBJECT_BASE + u32::from(c3.slot)));
    assert_eq!(g7, g6b);
    assert!(
        checks_first_excl <= 1,
        "first_candidate with source pulled Chars more than once: {checks_first_excl} fresh_mask checks"
    );
}

/// A scan looks at the objects in the zones its spec names (CR 115.1), so the
/// cards in libraries cost it nothing, for one zone and for several.
#[test]
fn a_scan_looks_at_no_card_of_another_zone() {
    let looks = |cards: u16, spec: &Target| {
        let mut w = World::new();
        w.put_bf(0, CARD_HEX);
        w.put_bf(1, CARD_HEX);
        w.put_gy(1, CARD_RELIC);
        for k in 0..cards {
            let seat = (k % 4) as u8;
            w.place_in(zone::library(usize::from(seat)), seat, CARD_PLAIN);
        }
        let mine = w.put_bf(0, CARD_PLAIN);
        let before = run_candidates(&mut w, spec, u16::MAX, 0).0;
        let at = OBJECT_BASE + u32::from(mine.slot);
        assert!(before.as_slice().contains(&at), "the last slot is found");
        w.g.looks = 0;
        let _ = run_candidates(&mut w, spec, u16::MAX, 0);
        let _ = run_first(&mut w, spec, u16::MAX, 2);
        w.g.looks
    };
    for spec in [CREATURE_ON_BF, CREATURE_BF_OR_GY] {
        assert_eq!(looks(0, &spec), looks(60, &spec));
    }
}
