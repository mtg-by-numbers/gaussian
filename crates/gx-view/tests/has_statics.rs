//! `Program::has_statics` (#360): whether any card of the program has a
//! static ability, so a game whose program has none never asks
//! [`Program::statics`] once per occupied slot - on a `ce` rebuild (`ce`'s
//! `add_statics`, one lookup per occupied slot below the mark) or on a pull
//! (`ce`'s quiet gate, one per dirty slot: CR 604.5, 604.6, 611.3).
//!
//! A counting program wraps the cards and answers the flag under test. A
//! board of twenty permanents at four seats costs twenty lookups on a
//! rebuild with the flag true and none with it false; a pull that re-tests
//! the dirty slots costs one lookup each with the flag true and none with it
//! false. The flag true walks the same entries: an anthem (CR 613.4c) still
//! pumps its controller's creatures.
//!
//! [`Program::statics_off_field`] names the cards whose statics work off the
//! battlefield: a rebuild asks no other card of a library, a hand or a
//! graveyard, and finds the same entries as one that asks them all.

gx_alloc::install!();

use core::cell::Cell;
use gx_state::event::{EmitDerived, Event, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
// The board's card types, as `gx-compile` numbers them (02).
use gx_compile::layout::types::CREATURE;
use gx_view::ce::SLOT_INPUTS;
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer, zone_bit};
use gx_view::derive::{self, Buffer, ViewId};

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = n4::N;

/// Card 1 is a 2/2 creature; card 2 a 2/2 creature with an anthem its
/// controller's creatures get +1/+1 (`w9_ce_quiet`'s fixture, CR 613.4c).
struct Book;

const ANTHEM: [Static; 1] = [Static {
    routine: 2,
    parts: 1,
    zones: 0,
}];

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        if card == 2 { &ANTHEM } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if routine != 2 || i != 0 {
            return None;
        }
        Some(Part {
            ext: 0,
            layer: layer::L7C,
            op: Op::ModPt,
            arg: 0,
            p: 1,
            t: 1,
            from_regs: false,
            cda: false,
            filter: Filter {
                self_only: false,
                types_any: CREATURE,
                ctl: Rel::You,
                other: false,
                attached: false,
            },
        })
    }
}

/// [`Book`] with the flag under test: counts `statics` calls and, while the
/// flag is false, answers no card's statics (a program with none).
struct Counting {
    calls: Cell<u64>,
    on: bool,
}

impl Program for Counting {
    fn face(&self, card: u16, face: u8) -> Face {
        Book.face(card, face)
    }
    fn statics(&self, card: u16, face: u8) -> &[Static] {
        self.calls.set(self.calls.get() + 1);
        if self.on {
            Book.statics(card, face)
        } else {
            &[]
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        Book.part(routine, i)
    }
    fn has_statics(&self) -> bool {
        self.on
    }
}

fn em(g: &mut St, d: &mut Dv, ev: &Event) {
    emit::<NoJournal, (), St>(g, d, &mut (), ev, &[]).expect("the event applies");
}

/// Card `card` under seat `seat`, on the battlefield; its slot.
fn create(g: &mut St, d: &mut Dv, card: u16, seat: u8) -> u16 {
    let slot = g.alloc_slot().expect("a free slot");
    let ev = Event::zone_move(
        0,
        u32::from(slot),
        pack_dest(zone::battlefield(N), Pos::Bottom),
        Cause::Create,
    )
    .with_b(u32::from(card) | u32::from(seat) << 24);
    em(g, d, &ev);
    slot
}

/// Five permanents a seat at four seats: twenty occupied slots.
fn world() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    for seat in 0..N as u8 {
        for _ in 0..5 {
            create(&mut g, &mut d, 1, seat);
        }
    }
    (g, d)
}

/// One permanent leaves the battlefield: a store input `ce` reads (`ZONE`),
/// so the next pull re-tests the dirty slots instead of answering `Fresh`.
fn leave(g: &mut St, d: &mut Dv) {
    let slot = g.zone_slots(zone::battlefield(N))[0];
    let o = g.obj(slot).expect("a battlefield object").to_u32();
    em(
        g,
        d,
        &Event::zone_move(
            0,
            o,
            pack_dest(zone::graveyard(0), Pos::Top),
            Cause::Destroy,
        ),
    );
}

/// The slots `ce`'s pull re-tests: the dirty ones in its read-set
/// ([`gx_view::ce::SLOT_INPUTS`]; no event here touches `ATTACH`, so the
/// gate's narrowed set equals it).
fn dirty_slots(d: &mut Dv) -> u64 {
    let regions = d.regions();
    (0..N * n4::S)
        .filter(|&si| regions.dirty_slot(si) & SLOT_INPUTS != 0)
        .count() as u64
}

fn pull(g: &St, d: &mut Dv, p: &Counting, w: &mut Scratch) -> u64 {
    let before = p.calls.get();
    derive::pull(g, d, p, w, ViewId::Ce).expect("ce");
    p.calls.get() - before
}

/// A program with no static ability never asks `statics`: the rebuild over
/// twenty permanents answers none, and a pull that re-tests the dirty slots
/// answers none either.
#[test]
fn no_static_never_asks_any_slot() {
    let (mut g, mut d) = world();
    let mut w = Box::new(Scratch::ZERO);
    let p = Counting {
        calls: Cell::new(0),
        on: false,
    };
    let armed = gx_alloc::check::arm();
    assert_eq!(pull(&g, &mut d, &p, &mut w), 0, "a rebuild");
    leave(&mut g, &mut d);
    assert!(dirty_slots(&mut d) > 0, "the pull has slots to re-test");
    assert_eq!(pull(&g, &mut d, &p, &mut w), 0, "a pull's dirty slots");
    assert_eq!(armed.disarm(), 0);
}

/// The flag true keeps the old behaviour: one lookup per occupied slot on
/// the rebuild, and one per dirty slot a pull re-tests.
#[test]
fn the_flag_true_asks_each_occupied_slot() {
    let (mut g, mut d) = world();
    let mut w = Box::new(Scratch::ZERO);
    let p = Counting {
        calls: Cell::new(0),
        on: true,
    };
    let occupied = g.zone_slots(zone::battlefield(N)).len() as u64;
    assert_eq!(occupied, 20, "the board's permanents");
    let armed = gx_alloc::check::arm();
    assert_eq!(pull(&g, &mut d, &p, &mut w), occupied, "a rebuild");
    leave(&mut g, &mut d);
    let dirty = dirty_slots(&mut d);
    assert!(dirty > 0, "the pull has slots to re-test");
    assert_eq!(pull(&g, &mut d, &p, &mut w), dirty, "a pull's dirty slots");
    assert_eq!(armed.disarm(), 0);
}

/// The flag true does not change what the walk finds: an anthem still pumps
/// its controller's creatures, whether the program is [`Book`] (the trait's
/// default, true) or [`Counting`] (which answers true explicitly).
#[test]
fn the_flag_true_walks_the_same_entries() {
    let mut seen = Vec::new();
    for on in [None, Some(true)] {
        let mut g = Box::new(St::EMPTY);
        let mut d = Box::new(Dv::ZERO);
        let mut w = Box::new(Scratch::ZERO);
        let anthem = create(&mut g, &mut d, 2, 0);
        let body = create(&mut g, &mut d, 1, 0);
        let p = Counting {
            calls: Cell::new(0),
            on: on.unwrap_or(true),
        };
        match on {
            None => {
                derive::pull(&*g, &mut *d, &Book, &mut *w, ViewId::Ce).expect("ce");
                derive::pull(&*g, &mut *d, &Book, &mut *w, ViewId::Chars).expect("chars");
            }
            Some(_) => {
                derive::pull(&*g, &mut *d, &p, &mut *w, ViewId::Ce).expect("ce");
                derive::pull(&*g, &mut *d, &p, &mut *w, ViewId::Chars).expect("chars");
            }
        }
        let power = |slot: u16| gx_view::chars::power(&d.view(), usize::from(slot));
        seen.push((power(body), power(anthem)));
    }
    assert_eq!(
        seen,
        [(Some(3), Some(3)), (Some(3), Some(3))],
        "the anthem's +1/+1, CR 613.4c"
    );
}

/// [`Book`] with a card 3 whose one static works in every zone (CR 604.3), and
/// the program's list of such cards, or none.
struct Zoned {
    calls: Cell<u64>,
    off_field: Option<[u64; 1]>,
}

const EVERYWHERE: [Static; 1] = [Static {
    routine: 2,
    parts: 1,
    zones: zone_bit::ALL,
}];

impl Program for Zoned {
    fn face(&self, card: u16, face: u8) -> Face {
        Book.face(card, face)
    }
    fn statics(&self, card: u16, face: u8) -> &[Static] {
        self.calls.set(self.calls.get() + 1);
        if card == 3 {
            &EVERYWHERE
        } else {
            Book.statics(card, face)
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        Book.part(routine, i)
    }
    fn statics_off_field(&self) -> Option<&[u64]> {
        self.off_field.as_ref().map(|w| &w[..])
    }
}

/// CR 113.6, 604.3: in a library, a hand and a graveyard only the cards the
/// program names are asked for their statics; every permanent is asked. The
/// entries, their order and their numbers are those of a rebuild that asks
/// every card, so the skipped ones had nothing to say.
#[test]
fn a_rebuild_asks_off_the_battlefield_only_the_named_cards() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let field = zone::battlefield(N);
    for z in [zone::library(0), zone::hand(1), zone::graveyard(2), field] {
        for card in [1, 2, 1, 3, 1, 2] {
            let slot = g.alloc_slot().expect("a free slot");
            let to = pack_dest(z, Pos::Bottom);
            let ev = Event::zone_move(0, u32::from(slot), to, Cause::Create);
            em(&mut g, &mut d, &ev.with_b(card));
        }
    }
    let rebuild = |off_field: Option<[u64; 1]>| {
        let p = Zoned {
            calls: Cell::new(0),
            off_field,
        };
        let (mut d, mut w) = (Box::new(Dv::ZERO), Box::new(Scratch::ZERO));
        derive::pull(&*g, &mut *d, &p, &mut *w, ViewId::Ce).expect("ce");
        (p.calls.get(), d)
    };
    let (all, every) = rebuild(None);
    let (some, named) = rebuild(Some([1 << 3]));
    assert_eq!(all, 24, "each card");
    assert_eq!(some, 6 + 3, "six permanents, and one named card a zone");
    assert!(every.ce_entries == named.ce_entries && every.ce_orders == named.ce_orders);
    assert_eq!(gx_view::ce::count(&named.view()), 2 + 4, "entries");
}
