//! The 704.5j legend groups rebuild only when a re-tested slot is legendary
//! now or was in a group of two or more: a refresh that changes no legend
//! leaves the table and the set alone, and every refresh still leaves the set
//! equal to a rebuild from zero (docs/hld/09-sba.md "Refresh", "Incremental
//! behaviour"; 09-legend-group; F17; CR 704.5j, 702.26b, 613.1b).

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_state::event::{Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer, zone_bit};
use gx_view::derive::{self, Pull, ViewId};
use gx_view::sba_cand::{self, obj, ty::LEGENDARY};

/// Two printings of one legendary creature: CR 704.5j names the same card, so
/// they share a group when one seat controls both.
const KING_A: u16 = 10;
const KING_B: u16 = 11;
const KING_C: u16 = 12;
/// Another legendary creature, a different name.
const QUEEN: u16 = 13;
/// A plain 2/2 creature, not legendary.
const PLAIN: u16 = 20;
/// A creature that takes control of every other creature (CR 613.1b, layer 2:
/// the usual way a permanent's controller moves in `chars`).
const STEALER: u16 = 30;
const TAKE: u16 = 300;
const TAKE_STATICS: [Static; 1] = [Static {
    routine: TAKE,
    parts: 1,
    zones: zone_bit::BATTLEFIELD,
}];

/// The printed name of each card: the KING printings share one.
fn name_of(card: u16) -> u32 {
    match card {
        KING_A | KING_B | KING_C => 100,
        QUEEN => 200,
        _ => 300 + u32::from(card),
    }
}

fn is_legend(card: u16) -> bool {
    matches!(card, KING_A | KING_B | KING_C | QUEEN)
}

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: CREATURE,
            supertypes: if is_legend(card) { LEGENDARY } else { 0 },
            power: 2,
            toughness: 2,
            name: name_of(card),
            ..Face::default()
        }
    }

    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        if card == STEALER { &TAKE_STATICS } else { &[] }
    }

    fn part(&self, routine: u16, _i: u8) -> Option<Part> {
        (routine == TAKE).then_some(Part {
            ext: 0,
            layer: layer::L2,
            op: Op::Control,
            arg: Part::EFFECT_CONTROLLER,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter {
                other: true,
                types_any: CREATURE,
                ..Filter::default()
            },
        })
    }
}

/// The group table's first byte: the part table's `sba_cand` seat checks start
/// at `4 + 24 x S/8 + 6` (01 ledger), and the 4-byte group entries follow.
const GROUPS_AT: usize = 4 + 24 * (S / 8) + 6;
/// A pattern no rebuild writes, in every byte of one group entry, the count
/// byte included (so a version that rebuilds on a stale count byte still
/// shows it).
const SENTINEL: [u8; 4] = [0xAA, 0xBB, 0xCC, 0xDD];

/// Slot `si`'s bit in a slot set.
fn bit(set: &[u8], si: u32) -> bool {
    set.get(si as usize / 8)
        .is_some_and(|&b| b & (1 << (si % 8)) != 0)
}

/// The store, the views, a fresh copy to rebuild into, and scratch.
struct World {
    g: Box<St>,
    d: Box<Dv>,
    full: Box<Dv>,
    x: Box<Scratch>,
    next: u32,
}

impl World {
    fn new() -> Self {
        Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            full: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            next: 0,
        }
    }

    fn em(&mut self, ev: Event) {
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[])
            .unwrap_or_else(|e| panic!("emit {ev:?}: {e:?}"));
    }

    /// Creates `card` on the battlefield owned (so controlled) by `seat`.
    fn create(&mut self, card: u16, seat: u8) -> u32 {
        let slot = self.next;
        self.next += 1;
        let bf = pack_dest(zone::battlefield(N), Pos::Bottom);
        self.em(Event::zone_move(0, slot, bf, Cause::Create)
            .with_b(u32::from(card) | u32::from(seat) << 24));
        slot
    }

    fn obj(&self, slot: u32) -> u32 {
        self.g.obj(slot as u16).expect("live").to_u32()
    }

    fn move_to(&mut self, slot: u32, to: u8) {
        let o = self.obj(slot);
        self.em(Event::zone_move(
            0,
            o,
            pack_dest(to, Pos::Top),
            Cause::Effect,
        ));
    }

    fn phase(&mut self, slot: u32, out: bool) {
        let o = self.obj(slot);
        let k = if out {
            EventKind::PhaseOut
        } else {
            EventKind::PhaseIn
        };
        self.em(Event::new(k, 0).with_a(o));
    }

    /// Pulls `sba_cand` and returns what the pull did.
    fn pull(&mut self) -> Pull {
        derive::pull(&*self.g, &mut *self.d, &Prog, &mut *self.x, ViewId::SbaCand).expect("built")
    }

    /// Slots and seats the last pull re-tested.
    fn entries(&mut self) -> u32 {
        match self.pull() {
            Pull::Fresh => 0,
            Pull::Refreshed { entries, .. } => entries,
        }
    }

    /// The 704.5j slot set as the incremental refresh leaves it.
    fn legend(&mut self) -> Vec<u8> {
        let c = sba_cand::pull(&*self.g, &mut *self.d, &Prog, &mut *self.x).expect("built");
        c.slots(obj::LEGEND).to_vec()
    }

    /// The incremental legend set equals one rebuilt from a zeroed `derived`.
    fn agrees_with_a_rebuild(&mut self, step: &str) {
        let got = self.legend();
        *self.full = Dv::ZERO;
        let c = sba_cand::pull(&*self.g, &mut *self.full, &Prog, &mut *self.x).expect("built");
        assert_eq!(
            got,
            c.slots(obj::LEGEND),
            "{step}: the incremental legend set differs from a rebuild"
        );
    }
}

/// A refresh that re-tests only a non-legendary permanent rebuilds nothing: the
/// group table keeps its bytes. On the version that rebuilt whenever the last
/// refresh had left a group, the table was zeroed and refilled here.
#[test]
fn a_refresh_that_changes_no_legend_keeps_the_group_table() {
    let mut w = World::new();
    let king = w.create(KING_A, 0);
    let plain = w.create(PLAIN, 0);
    assert!(w.entries() >= 2, "the first pull tested both slots");
    let set = w.legend();
    assert!(!bit(&set, king), "one legend is a group of one");
    // Every byte of the group entry, the count byte too.
    assert!(GROUPS_AT + 4 <= w.d.sba_cand.len(), "the table is there");
    w.d.sba_cand[GROUPS_AT..GROUPS_AT + 4].copy_from_slice(&SENTINEL);
    // The non-legendary creature is tapped and takes damage: re-tested, and
    // its key was `None` before and is `None` now, so nobody's group changes.
    let o = w.obj(plain);
    w.em(Event::new(EventKind::MarkDamage, 0).with_a(o).with_c(1));
    w.em(Event::tap(0, o));
    assert!(w.entries() >= 1, "the damage re-tested the slot");
    assert_eq!(
        w.d.sba_cand[GROUPS_AT..GROUPS_AT + 4],
        SENTINEL,
        "a refresh that changes no legend rebuilt the group table"
    );
}

/// A scripted four-seat game: after every event the incremental set equals a
/// rebuild, and holds exactly the slots in a group of two or more. A legend
/// enters, a second printing of it joins, the first leaves, a printing under
/// another controller joins no group, a layer-2 control effect pairs two, a
/// legendary permanent of another name joins none, and a phased-out member
/// leaves its group (CR 704.5j, 613.1b, 702.26b).
#[test]
fn the_legend_set_follows_the_events_and_a_rebuild() {
    let mut w = World::new();
    let a = w.create(KING_A, 0);
    w.agrees_with_a_rebuild("one legend enters");
    assert!(!bit(&w.legend(), a), "a group of one is no group");

    let b = w.create(KING_B, 0);
    let set = w.legend();
    assert!(bit(&set, a) && bit(&set, b), "two printings, one seat");
    w.agrees_with_a_rebuild("a second printing joins");

    w.move_to(a, zone::graveyard(0));
    let set = w.legend();
    assert!(
        !bit(&set, a) && !bit(&set, b),
        "the departed printing takes the group with it"
    );
    w.agrees_with_a_rebuild("the first printing leaves");

    let c = w.create(KING_C, 2);
    assert!(!bit(&w.legend(), c), "another controller is another group");
    w.agrees_with_a_rebuild("a printing under a third seat enters");

    // A layer-2 control effect takes every other creature (CR 613.1b): the two
    // printings now share a controller, and neither of them entered or left.
    let stealer = w.create(STEALER, 0);
    let set = w.legend();
    assert!(
        bit(&set, b) && bit(&set, c),
        "the control effect pairs them"
    );
    assert!(!bit(&set, stealer), "the stealer is no legend");
    w.agrees_with_a_rebuild("a control effect pairs the two printings");

    let q = w.create(QUEEN, 0);
    let set = w.legend();
    assert!(
        bit(&set, b) && bit(&set, c) && !bit(&set, q),
        "another legendary name joins no group"
    );
    w.agrees_with_a_rebuild("a legend of another name enters");

    w.phase(b, true);
    let set = w.legend();
    assert!(
        !bit(&set, b) && !bit(&set, c),
        "a phased-out permanent is no group member (702.26b)"
    );
    w.agrees_with_a_rebuild("a member phases out");

    w.phase(b, false);
    let set = w.legend();
    assert!(bit(&set, b) && bit(&set, c), "it is back in its group");
    w.agrees_with_a_rebuild("the member phases in");

    w.move_to(stealer, zone::graveyard(0));
    let set = w.legend();
    assert!(
        !bit(&set, b) && !bit(&set, c),
        "the two no longer share a controller"
    );
    w.agrees_with_a_rebuild("the control effect ends");
}

/// The partner case: two legends in one group, and the one that is re-tested
/// stops being a legend without the other being re-tested. Its own bit was set,
/// so a rebuild has to run and clear the partner's; a refresh that only asked
/// "is a re-tested slot legendary now" would leave both bits.
#[test]
fn a_member_that_stops_being_legendary_clears_its_partner() {
    let mut w = World::new();
    let a = w.create(KING_A, 0);
    let b = w.create(KING_B, 0);
    let set = w.legend();
    assert!(bit(&set, a) && bit(&set, b), "one group of two");
    // Only `a` is dirty: a phase-out moves nobody else's key.
    w.phase(a, true);
    assert!(w.entries() >= 1, "the refresh re-tested the slot");
    let set = w.legend();
    assert!(
        !bit(&set, a) && !bit(&set, b),
        "the partner's bit clears with the member that left the group"
    );
    w.agrees_with_a_rebuild("a member stops being legendary");
}

/// CR 704.5j: a group check looks at the battlefield. A changed legend costs the
/// same with no library and with sixty cards in libraries.
#[test]
#[cfg(debug_assertions)]
fn a_changed_legend_asks_no_library_card() {
    gx_alloc::alone!();
    let probes = |cards: u32| {
        let mut w = World::new();
        for k in 0..cards {
            let seat = (k % N as u32) as u8;
            let to = pack_dest(zone::library(usize::from(seat)), Pos::Bottom);
            w.em(Event::zone_move(0, k, to, Cause::Create)
                .with_b(u32::from(QUEEN) | u32::from(seat) << 24));
        }
        w.next = cards;
        let king = w.create(KING_A, 0);
        w.create(KING_B, 0);
        w.create(PLAIN, 1);
        let _ = w.pull();
        let o = w.obj(king);
        let before = sba_cand::group_probes();
        w.em(Event::new(EventKind::Tap, 0).with_a(o));
        w.em(Event::new(EventKind::AddCounters, 0)
            .with_seat(gx_state::event::SEAT_NONE)
            .with_a(o)
            .with_c(1 | (1 << 8)));
        let _ = w.pull();
        let n = sba_cand::group_probes() - before;
        assert!(bit(&w.legend(), king), "two of one name");
        w.agrees_with_a_rebuild("a counter");
        n
    };
    assert_eq!(probes(0), probes(60));
}

/// The whole `sba_cand` region, not only the 704.5j set, equals a rebuild from
/// a zeroed `derived` once a legend alone in its group leaves: the refresh
/// skips the group rebuild (no other slot's membership moved), so the group
/// table must hold nothing of the departed legend between refreshes. A search
/// world compares these bytes with a rebuild (issue 6460: a commander moved
/// from the battlefield to its owner's hand left its group entry behind).
#[test]
fn a_lone_legend_that_leaves_leaves_no_group_behind() {
    for leave in ["hand", "phase out", "graveyard"] {
        let mut w = World::new();
        let king = w.create(KING_A, 1);
        let queen = w.create(QUEEN, 2);
        w.create(PLAIN, 1);
        let _ = w.pull();
        match leave {
            "hand" => w.move_to(king, zone::hand(1)),
            "phase out" => w.phase(king, true),
            _ => w.move_to(king, zone::graveyard(1)),
        }
        let _ = w.pull();
        let kept = w.d.sba_cand.to_vec();
        *w.full = Dv::ZERO;
        let _ = derive::pull(&*w.g, &mut *w.full, &Prog, &mut *w.x, ViewId::SbaCand)
            .expect("built");
        let at = kept
            .iter()
            .zip(w.full.sba_cand.iter())
            .position(|(a, b)| a != b);
        assert_eq!(
            at, None,
            "{leave}: the region differs from a rebuild at byte {at:?} (groups at {GROUPS_AT})"
        );
        assert!(!bit(&w.legend(), queen), "the other legend is alone");
    }
}
