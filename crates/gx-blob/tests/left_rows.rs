//! Left rows of the combat table (CR 508.5) in a blob: which slot the creature had does not show,
//! whom it attacked does, and a seat that may not know where the creature is now is not told
//! (docs/hld/12-state-blob.md "Canonical order", "Redact"; docs/hld/10-combat.md).

gx_alloc::install!();

use gx_blob::StoreCodec;
use gx_blob::canon::n4::{Work, canon};
use gx_blob::redact::{Room, redact};
use gx_state::event::emit::{left_defending, left_rows};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::store::n4::{Derived, Store};
use gx_state::zone::{self, Cause, Pos, pack_dest};

fn em(g: &mut Store, d: &mut Derived, ev: Event) {
    emit::<NoJournal, (), Store>(g, d, &mut (), &ev, &[]).unwrap();
}

/// Creatures of seat 0 with the cards 700, 701.. in `slots`; each attacks the seat beside it, in
/// the order given, and leaves combat.
fn left(slots: &[(u32, u32)]) -> (Box<Store>, Box<Derived>, Vec<u32>) {
    let mut g = Box::new(Store::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(1));
    let mut d = Box::new(Derived::ZERO);
    let bf = pack_dest(zone::battlefield(4), Pos::Bottom);
    for (i, &(slot, _)) in slots.iter().enumerate() {
        let ev = Event::zone_move(0, slot, bf, Cause::Create).with_b(700 + i as u32);
        em(&mut g, &mut d, ev);
    }
    let refs: Vec<u32> = slots
        .iter()
        .map(|s| g.obj(s.0 as u16).unwrap().to_u32())
        .collect();
    for (&a, &(_, seat)) in refs.iter().zip(slots) {
        let ev = Event::new(K::DeclareAttacker, 1).with_a(a);
        em(&mut g, &mut d, ev.with_b(seat).with_c(seat + 1));
        em(&mut g, &mut d, Event::new(K::RemoveFromCombat, 1).with_a(a));
    }
    assert_eq!(left_rows(&g.combatants), slots.len());
    (g, d, refs)
}

fn blob(g: &Store) -> Vec<u8> {
    let (mut w, mut out) = (Box::new(Work::ZERO), Box::new(Store::EMPTY));
    let mut b = vec![0u8; Store::MAX_BYTES];
    let n = canon(g, &mut w, &mut out).unwrap().encode(&mut b).unwrap();
    b.truncate(n);
    b
}

#[test]
fn a_left_row_saves_whom_it_attacked_and_not_its_slot() {
    let a = blob(&left(&[(3, 1), (8, 2)]).0);
    assert!(a == blob(&left(&[(8, 1), (3, 2)]).0), "a slot swap shows");
    assert!(a != blob(&left(&[(3, 1), (8, 3)]).0), "another player is lost");
    assert!(a != blob(&left(&[(3, 2), (8, 1)]).0), "who attacked whom is lost");
    let mut into = Box::new(Store::EMPTY);
    into.decode(&a).unwrap();
    assert_eq!(left_rows(&into.combatants), 2);
    assert!(blob(&into) == a, "a saved game saves the same again");
}

#[test]
fn a_left_row_does_not_name_a_card_the_seat_may_not_know() {
    let (mut g, mut d, refs) = left(&[(3, 1), (8, 2)]);
    let lib = pack_dest(zone::library(0), Pos::Bottom);
    em(&mut g, &mut d, Event::zone_move(2, refs[0], lib, Cause::Effect));
    em(&mut g, &mut d, Event::new(K::Shuffle, 3).with_seat(0));
    let mut raw = vec![0u8; Store::MAX_BYTES];
    let n = g.encode(&mut raw).unwrap();
    let mut out = vec![0u8; Store::MAX_BYTES];
    let k = redact(&raw[..n], 3, &mut Box::new(Room::<Store>::ZERO), &mut out).unwrap();
    let mut seen = Box::new(Store::EMPTY);
    seen.decode(&out[..k]).unwrap();
    assert_eq!(left_defending(&g.combatants, refs[0]), 2);
    assert_eq!(left_defending(&seen.combatants, refs[0]), 0, "named");
    assert_eq!(left_defending(&seen.combatants, refs[1]), 3, "public");
    assert_eq!(left_rows(&seen.combatants), 2);
}
