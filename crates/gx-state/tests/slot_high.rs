//! The slot high-water mark (01 "Slot high-water mark"; 14 "Capacity fixed,
//! cost follows use"): the allocation fold raises the store's mark, a freed
//! slot never lowers it, the lowest free slot is reused below it, rollback
//! restores it, `derived`'s mark never goes down and covers every slot a
//! rollback marked, and a fork into a buffer that held a game with a higher
//! mark equals a whole copy (D6, D11; CR 111.7, 400.7, 734.1).

gx_alloc::install!();

use gx_state::event::{EmitDerived, Event, emit, open_mark, rollback};
use gx_state::journal::{NoJournal, Undo};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

fn em<J: gx_state::journal::Journal>(g: &mut St, d: &mut Dv, ev: Event) -> Option<ObjRef> {
    emit::<J, (), St>(g, d, &mut (), &ev, &[]).ok()
}

fn create<J: gx_state::journal::Journal>(g: &mut St, d: &mut Dv, slot: u16) -> u32 {
    let ev = Event::zone_move(
        0,
        u32::from(slot),
        pack_dest(zone::battlefield(4), Pos::Bottom),
        Cause::Create,
    )
    .with_b(7);
    em::<J>(g, d, ev).map_or(0, |r| r.to_u32())
}

fn cease(g: &mut St, d: &mut Dv, o: u32) {
    let ev = Event::zone_move(0, o, pack_dest(zone::NONE, Pos::Top), Cause::Cease);
    assert!(em::<NoJournal>(g, d, ev).is_some());
}

fn derived_high(d: &mut Dv) -> usize {
    EmitDerived::regions(d).high()
}

#[test]
fn the_allocation_fold_keeps_the_mark_and_rollback_restores_it() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut before = Box::new(St::EMPTY);
    let armed = gx_alloc::check::arm();
    assert_eq!(g.header.slot_high, 0);
    let objs = [0u16, 1, 2].map(|s| create::<NoJournal>(&mut g, &mut d, s));
    assert_eq!(g.header.slot_high, 3);
    // Freeing a slot never lowers the mark; the lowest free slot is reused
    // below it.
    cease(&mut g, &mut d, objs[1]);
    assert_eq!(g.header.slot_high, 3);
    assert_eq!(g.alloc_slot(), Some(1));
    create::<NoJournal>(&mut g, &mut d, 1);
    assert_eq!(g.header.slot_high, 3);
    assert_eq!(g.alloc_slot(), Some(3));
    // Under a mark: two new slots raise it; rollback restores it and the
    // slots' bytes, while `derived`'s mark stays over the slots it marked.
    *before = *g;
    let h = open_mark::<Undo, (), St>(&mut g, &()).expect("mark");
    create::<Undo>(&mut g, &mut d, 3);
    create::<Undo>(&mut g, &mut d, 4);
    assert_eq!(g.header.slot_high, 5);
    assert_eq!(derived_high(&mut d), 5);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), h, &mut [], &[]).expect("rollback");
    assert_eq!(g.header.slot_high, 3);
    assert!(gx_state::fork::n4::live_eq(&g, &before));
    assert_eq!(
        derived_high(&mut d),
        5,
        "derived's mark never goes down (D11)"
    );
    let r = EmitDerived::regions(&mut *d);
    assert!(
        r.summary_word(0) & 1 << 4 != 0,
        "the rolled-back slot is re-tested"
    );
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn a_fork_over_a_higher_mark_equals_a_whole_copy() {
    // The destination held a game with more slots in use.
    let mut other = Box::new(St::EMPTY);
    let mut od = Box::new(Dv::ZERO);
    for s in 0..90u16 {
        create::<NoJournal>(&mut other, &mut od, s);
    }
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let objs = [0u16, 1, 2, 3].map(|s| create::<NoJournal>(&mut g, &mut d, s));
    cease(&mut g, &mut d, objs[2]);
    let (mut a, mut ad) = (other.clone(), od.clone());
    let (mut b, mut bd) = (other.clone(), od.clone());
    let armed = gx_alloc::check::arm();
    *a = *g;
    *ad = *d;
    gx_state::fork::n4::fork(&g, &d, &mut b, &mut bd);
    assert_eq!(armed.disarm(), 0);
    assert!(gx_state::fork::n4::live_eq(&a, &b));
    assert!(*ad == *bd);
    // And the same events after it: reuse below the mark, then past it.
    for x in [(&mut a, &mut ad), (&mut b, &mut bd)] {
        create::<NoJournal>(x.0, x.1, 2);
        create::<NoJournal>(x.0, x.1, 4);
    }
    assert_eq!(a.header.slot_high, 5);
    assert!(gx_state::fork::n4::live_eq(&a, &b));
    assert!(*ad == *bd);
}
