//! `Object::more_counters` says the object holds more counter kinds than
//! the three inline cells (a spill chain exists). An object with no spilled
//! cell has the chain terminator `zone::END` in its `spill` field, so the
//! flag is false for zero and for three kinds and true for four.

gx_alloc::install!();

use gx_encode::view::{Board, SeatView};
use gx_state::event::{Event, EventKind as K, SEAT_NONE, emit};
use gx_state::journal::NoJournal;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

fn put(g: &mut St, d: &mut Dv, slot: u32, card: u32) {
    let ev = Event::zone_move(
        0,
        slot,
        pack_dest(zone::battlefield(n4::N), Pos::Bottom),
        Cause::Create,
    )
    .with_b(card);
    assert!(emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).is_ok());
}

fn add(g: &mut St, d: &mut Dv, slot: u32, kind: u32) {
    let inc = u32::from(g.slots[slot as usize].incarnation);
    let ev = Event::new(K::AddCounters, 0)
        .with_seat(SEAT_NONE)
        .with_a(slot | inc << 16)
        .with_c(kind | (1 << 8));
    assert!(emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).is_ok());
}

#[test]
fn more_counters_follows_the_spill_chain() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    for slot in 0..3 {
        put(&mut g, &mut d, slot, 100 + slot);
    }
    for kind in 1..=3 {
        add(&mut g, &mut d, 1, kind);
    }
    for kind in 1..=4 {
        add(&mut g, &mut d, 2, kind);
    }
    let v = SeatView::new(Board::new(&mut *g, None), 0);
    let flags: Vec<bool> = v.objects().map(|o| o.more_counters).collect();
    assert_eq!(flags, [false, false, true], "zero, three and four kinds");
}
