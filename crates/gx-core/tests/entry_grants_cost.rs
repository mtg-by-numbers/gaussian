//! What entry grants cost (CR 614.1c, 614.12, 122.6): a program that has
//! grant cards, none of them on the battlefield, leaves a land drop on the
//! unreplaced fast path with no staging pass, and a batch of entering
//! permanents reads the battlefield's granters once, not once per entering
//! object. Every engine call runs armed and allocates nothing.
gx_alloc::install!();

use core::cell::Cell;

use gx_compile::layout::types::{CREATURE, LAND};
use gx_core::act::{self, Acted};
use gx_prog::enter::{Entry, Grant, flags};
use gx_prog::filter::Subtypes;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program};
use gx_view::derive::{PullCx, Source, Work};
use gx_view::sba_cand::{counter, counters_in};

type St = n4::Store;
type Dv = n4::Derived;

const SUB_ANGEL: u16 = 1;

const FONT_SERAPH: u16 = 501;
const DAWN_ANGEL: u16 = 502;
const MEADOW: u16 = 503;
const TAPPED_MEADOW: u16 = 504;

const FONT_GRANTS: [Grant; 1] = [Grant {
    types_any: 0,
    subtype: SUB_ANGEL,
    counter: counter::PLUS_ONE,
    n: 1,
    per_types: 0,
    per_subtype: SUB_ANGEL,
    flags: 0,
    ..Grant::NONE
}];

/// A program that has grant cards (and optionally own entries); `reads` counts
/// the `entry_grants` calls.
#[derive(Default)]
struct Book {
    reads: Cell<u32>,
    entries: bool,
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let types = if matches!(card, MEADOW | TAPPED_MEADOW) {
            LAND
        } else {
            CREATURE
        };
        Face {
            types,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn subtypes(&self, card: u16, _face: u8) -> Subtypes {
        match card {
            FONT_SERAPH | DAWN_ANGEL => [SUB_ANGEL, 0, 0, 0, 0, 0],
            _ => [0; gx_prog::filter::SUBTYPE_CELLS],
        }
    }
    fn has_entries(&self) -> bool {
        self.entries
    }
    fn entry(&self, card: u16, _face: u8) -> Entry {
        if self.entries && card == TAPPED_MEADOW {
            Entry {
                flags: flags::TAPPED,
                ..Entry::NONE
            }
        } else {
            Entry::NONE
        }
    }
    fn has_entry_grants(&self) -> bool {
        true
    }
    fn entry_grants(&self, card: u16, _face: u8) -> &[Grant] {
        self.reads.set(self.reads.get() + 1);
        if card == FONT_SERAPH {
            &FONT_GRANTS
        } else {
            &[]
        }
    }
}

struct NoLog;
impl FullLog for NoLog {
    fn append(&mut self, _: &Event) {}
    fn mark(&self) -> FullMark {
        FullMark {
            ring_tail: 0,
            chain_hash: 0,
        }
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

fn new_world() -> (Box<St>, Box<Dv>, Box<Scratch>) {
    let g = Box::new(St::EMPTY);
    let d = Box::new(Dv::ZERO);
    let x = Box::new(Scratch::ZERO);
    (g, d, x)
}

fn put(g: &mut St, d: &mut Dv, seat: u8, zone_id: u8, card: u16) -> ObjRef {
    let slot = {
        let r = g.regions();
        (0..r.slots.len())
            .find(|&i| zone::bit(r.free, i))
            .expect("free slot")
    };
    let ev = Event::zone_move(
        0,
        slot as u32 | u32::from(card) << 16,
        pack_dest(zone_id, Pos::Top),
        Cause::Create,
    )
    .with_b(u32::from(card) | u32::from(seat) << 24);
    let mut log = NoLog;
    gx_state::event::emit::<Full, _, _>(g, d, &mut log, &ev, &[]).expect("put")
}

/// The first row left in `Scratch`'s replacement buffer: a batch that took a
/// staging pass stages its rows there, and the fast path, which reads the
/// proposed events as they stand, leaves the buffer untouched.
fn staged_row(w: &mut Scratch) -> Event {
    w.work()
        .repl
        .and_then(|buf| buf.ev.first().copied())
        .unwrap_or(Event::ZERO)
}

fn counters_of(g: &St, slot: usize, id: u8) -> u32 {
    let f = g.facts();
    counters_in(f.counter_spill, &f.slots[slot], id)
}

fn run_batch(
    g: &mut St,
    d: &mut Dv,
    x: &mut Scratch,
    prog: &dyn Program,
    events: &[Event],
) -> Acted {
    let _arm = gx_alloc::check::arm();
    let mut pcx = PullCx {
        prog,
        work: Work::work(x),
    };
    let mut log = NoLog;
    act::act::<Full, _, _>(g, d, &mut log, &mut pcx, events, &[], &[]).expect("act succeeds")
}

/// A program whose only granter card sits in a library (CR 614.1c, 614.12:
/// grants come from permanents on the battlefield) leaves a land drop on the
/// fast path: no staging pass, and no grant read at all.
#[test]
fn a_granter_in_a_library_leaves_the_fast_path() {
    let (mut g, mut d, mut w) = new_world();
    let book = Book::default();
    let bf = zone::battlefield(4);
    let hand0 = zone::hand(0);
    let lib0 = zone::library(0);

    put(&mut g, &mut d, 0, lib0, FONT_SERAPH);
    let land = put(&mut g, &mut d, 0, hand0, MEADOW);

    let ev = Event::zone_move(0, land.to_u32(), pack_dest(bf, Pos::Top), Cause::Play);
    let res = run_batch(&mut g, &mut d, &mut w, &book, &[ev]);

    assert!(
        matches!(res, Acted::Done { emitted: 1, .. }),
        "the land's move committed alone: {res:?}"
    );
    assert_eq!(
        g.regions().slots[usize::from(land.slot)].zone,
        bf,
        "the land entered the battlefield"
    );
    assert_eq!(
        staged_row(&mut w),
        Event::ZERO,
        "the batch nothing grants read no staged copy"
    );
    assert_eq!(
        book.reads.get(),
        0,
        "and read no card's grants (the battlefield holds none)"
    );
}

/// A granter already on the battlefield: five Angels entering in one batch
/// each get the count of the three Angels there before the batch, and the
/// battlefield's grants are read once for the batch, not once per object.
#[test]
fn five_creatures_entering_read_the_granters_once() {
    let (mut g, mut d, mut w) = new_world();
    let book = Book::default();
    let bf = zone::battlefield(4);
    let hand0 = zone::hand(0);

    // Font Seraph (the granter) and two Dawn Angels: three Angels already.
    put(&mut g, &mut d, 0, bf, FONT_SERAPH);
    put(&mut g, &mut d, 0, bf, DAWN_ANGEL);
    put(&mut g, &mut d, 0, bf, DAWN_ANGEL);

    let mut five = [ObjRef::NONE; 5];
    let mut batch = [Event::ZERO; 5];
    for (i, cell) in five.iter_mut().enumerate() {
        let a = put(&mut g, &mut d, 0, hand0, DAWN_ANGEL);
        *cell = a;
        batch[i] = Event::zone_move(0, a.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect);
    }

    let res = run_batch(&mut g, &mut d, &mut w, &book, &batch);

    assert!(
        matches!(res, Acted::Done { emitted: 10, .. }),
        "five moves and their five counter rows in one batch: {res:?}"
    );
    assert_eq!(
        book.reads.get(),
        6,
        "three battlefield permanents read once by the grant gate and once by the \
         granter list, not once per entering object (15 before)"
    );
    for a in &five {
        assert_eq!(
            counters_of(&g, usize::from(a.slot), counter::PLUS_ONE),
            3,
            "each entering Angel counts the three already on the battlefield"
        );
    }
}

/// #1458 item 28 (entering.rs hot-path gate): when `has_entry_grants()` is
/// true (a granter sits in a library) with ZERO granters on the battlefield,
/// an own-entry permanent (unconditional `flags::TAPPED` land) must skip
/// `Granters::read` (no second battlefield walk or `Chars` pull inside
/// `entering::apply`).
#[test]
fn own_entry_permanent_with_zero_battlefield_granters_skips_granters_read() {
    let (mut g, mut d, mut w) = new_world();
    let book = Book {
        reads: Cell::new(0),
        entries: true,
    };
    let bf = zone::battlefield(4);
    let hand0 = zone::hand(0);
    let lib0 = zone::library(0);

    put(&mut g, &mut d, 0, lib0, FONT_SERAPH);
    put(&mut g, &mut d, 0, bf, DAWN_ANGEL);
    put(&mut g, &mut d, 0, bf, DAWN_ANGEL);
    put(&mut g, &mut d, 0, bf, DAWN_ANGEL);
    let land = put(&mut g, &mut d, 0, hand0, TAPPED_MEADOW);

    let ev = Event::zone_move(0, land.to_u32(), pack_dest(bf, Pos::Top), Cause::Play);
    let res = run_batch(&mut g, &mut d, &mut w, &book, &[ev]);

    assert!(
        matches!(res, Acted::Done { emitted: 1, .. }),
        "tapped land committed alone: {res:?}"
    );
    let sl = &g.regions().slots[usize::from(land.slot)];
    assert_eq!(sl.zone, bf);
    assert_ne!(sl.status & status::TAPPED, 0, "own TAPPED still applied");
    assert_eq!(
        book.reads.get(),
        3,
        "only gate::battlefield_grants walked the three battlefield permanents; \
         Granters::read did not run (6 before)"
    );
}
