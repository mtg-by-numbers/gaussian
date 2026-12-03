//! `PushSpell` on a damaged permanent (CR 400.7, 601.2a): the card that
//! leaves the battlefield as a spell is a new object, so the header's
//! damaged-permanent count drops with its damage, and rollback restores it
//! (01-header.toml `damaged`; D-P3, #392, #1375 item 14).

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

/// A four-seat store with one battlefield creature, slot 20, damaged once.
fn board() -> (Box<St>, Box<Dv>, u32) {
    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 4;
    let mut d = Box::new(Dv::ZERO);
    let bf = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    let ev = Event::zone_move(0, 20, bf, Cause::Create).with_b(7);
    let o = emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[])
        .unwrap()
        .to_u32();
    (g, d, o)
}

fn damage(g: &mut St, d: &mut Dv, o: u32) {
    let ev = Event::new(K::MarkDamage, 1).with_a(o).with_c(1);
    assert!(em::<NoJournal>(g, d, ev));
}

/// The header's count, checked against the recount of the slots.
fn count(g: &St) -> u16 {
    assert_eq!(g.damaged(), Ok(()));
    assert_eq!(g.header.damaged, damaged_of(&g.slots, n4::N));
    g.header.damaged
}

#[test]
fn push_spell_of_a_damaged_permanent_drops_the_count() {
    let (mut g, mut d, o) = board();
    damage(&mut g, &mut d, o);
    let armed = gx_alloc::check::arm();
    assert_eq!(count(&g), 1, "one battlefield creature with 1 damage");

    let spell = Event::new(K::PushSpell, 1).with_a(o).with_b(0).with_seat(1);
    assert!(em::<NoJournal>(&mut g, &mut d, spell));
    assert_eq!(
        g.header.damaged, 0,
        "the new object on the stack has no damage (CR 400.7)"
    );
    assert_eq!(count(&g), 0);
    assert_eq!(g.slots[20].zone, zone::stack(n4::N));
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn rollback_restores_the_count() {
    let (mut g, mut d, o) = board();
    damage(&mut g, &mut d, o);
    assert_eq!(count(&g), 1);
    let before = g.header;
    let armed = gx_alloc::check::arm();
    let h = open_mark::<Undo, (), St>(&mut g, &()).expect("mark");
    let spell = Event::new(K::PushSpell, 1).with_a(o).with_b(0).with_seat(1);
    assert!(em::<Undo>(&mut g, &mut d, spell));
    assert_eq!(g.header.damaged, 0);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), h, &mut [], &[]).expect("rollback");
    assert_eq!(g.header, before, "the header is byte-equal after rollback");
    assert_eq!(g.header.damaged, 1);
    assert_eq!(count(&g), 1);
    assert_eq!(armed.disarm(), 0);
}
