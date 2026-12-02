//! The store header's damaged-permanent count (01-header.toml `damaged`;
//! D-P3, #392): the slots with marked damage or the deathtouch mark, kept by
//! `MarkDamage`, `ClearDamage`, `DeathtouchSeen` and the moves that make a
//! new object; rollback restores it; the recount agrees at every step (CR
//! 120.3, 514.2, 702.2b, 704.5h, 400.7).

gx_alloc::install!();

use gx_state::event::verify::{Damaged, damaged_of};
use gx_state::event::{Event, EventKind as K, emit, open_mark, rollback};
use gx_state::journal::{Journal, NoJournal, Undo};
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

fn em<J: Journal>(g: &mut St, d: &mut Dv, ev: Event) -> bool {
    emit::<J, (), St>(g, d, &mut (), &ev, &[]).is_ok()
}

fn create(g: &mut St, d: &mut Dv, slot: u32) -> u32 {
    let bf = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    let ev = Event::zone_move(0, slot, bf, Cause::Create).with_b(7);
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[])
        .unwrap()
        .to_u32()
}

fn mark(o: u32, n: u32, deathtouch: bool) -> Event {
    Event::new(K::MarkDamage, 0)
        .with_a(o)
        .with_c(n)
        .with_flags(u8::from(deathtouch))
}

fn clear(o: u32, b: u32) -> Event {
    Event::new(K::ClearDamage, 0).with_a(o).with_b(b)
}

fn seen(o: u32) -> Event {
    Event::new(K::DeathtouchSeen, 0).with_a(o)
}

/// The header's count, checked against the recount.
fn count(g: &St) -> u16 {
    assert_eq!(g.damaged(), Ok(()));
    assert_eq!(g.header.damaged, damaged_of(&g.slots, n4::N));
    g.header.damaged
}

#[test]
fn every_damage_writer_keeps_the_count() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let o = [0, 1, 2, 3].map(|s| create(&mut g, &mut d, s));
    let armed = gx_alloc::check::arm();
    assert_eq!(count(&g), 0);
    assert!(em::<NoJournal>(&mut g, &mut d, mark(o[0], 2, false)));
    assert!(em::<NoJournal>(&mut g, &mut d, mark(o[1], 3, false)));
    assert_eq!(count(&g), 2, "two damaged");
    assert!(em::<NoJournal>(&mut g, &mut d, mark(o[0], 1, false)));
    assert_eq!(count(&g), 2, "a second mark on one");
    assert!(em::<NoJournal>(&mut g, &mut d, clear(o[0], 0)));
    assert_eq!(count(&g), 1, "all its damage removed (514.2)");
    assert!(em::<NoJournal>(&mut g, &mut d, clear(o[1], 1)));
    assert_eq!(count(&g), 1, "a partial removal leaves damage");
    // Deathtouch with no damage counts (702.2b).
    assert!(em::<NoJournal>(&mut g, &mut d, mark(o[2], 0, true)));
    assert_eq!(count(&g), 2);
    assert!(em::<NoJournal>(&mut g, &mut d, mark(o[1], 1, true)));
    assert!(em::<NoJournal>(&mut g, &mut d, seen(o[1])));
    assert_eq!(count(&g), 2, "the mark is read; its damage stays");
    assert!(em::<NoJournal>(&mut g, &mut d, seen(o[2])));
    assert_eq!(count(&g), 1, "the mark was all it had (704.5h)");
    // A damaged permanent leaves: the new object has none (400.7).
    let gy = pack_dest(zone::graveyard(0), Pos::Top);
    let die = Event::zone_move(0, o[1], gy, Cause::Destroy);
    assert!(em::<NoJournal>(&mut g, &mut d, die));
    assert_eq!(count(&g), 0);
    // A refused fold (a stale object) changes nothing.
    assert!(!em::<NoJournal>(&mut g, &mut d, mark(o[1], 4, false)));
    assert_eq!(count(&g), 0);
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn rollback_restores_the_count() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let o = [0, 1, 2].map(|s| create(&mut g, &mut d, s));
    assert!(em::<NoJournal>(&mut g, &mut d, mark(o[0], 2, true)));
    assert_eq!(count(&g), 1);
    let before = g.header;
    let armed = gx_alloc::check::arm();
    let h = open_mark::<Undo, (), St>(&mut g, &()).expect("mark");
    assert!(em::<Undo>(&mut g, &mut d, mark(o[1], 2, false)));
    assert!(em::<Undo>(&mut g, &mut d, mark(o[2], 0, true)));
    assert!(em::<Undo>(&mut g, &mut d, seen(o[0])));
    let gy = pack_dest(zone::graveyard(0), Pos::Top);
    assert!(em::<Undo>(
        &mut g,
        &mut d,
        Event::zone_move(0, o[0], gy, Cause::Destroy)
    ));
    assert_eq!(count(&g), 2);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), h, &mut [], &[]).expect("rollback");
    assert_eq!(g.header, before, "the header is byte-equal after rollback");
    assert_eq!(count(&g), 1);
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn the_recount_finds_a_stale_count() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let o = create(&mut g, &mut d, 0);
    assert!(em::<NoJournal>(&mut g, &mut d, mark(o, 1, false)));
    assert_eq!(count(&g), 1);
    g.header.damaged = 0;
    assert_eq!(g.damaged(), Err(1));
}
