//! ObjRef resolve and incarnation: a reference to an object that changed
//! zones no longer resolves.
//!
//! Design: docs/hld/01-store-identity-zones.md, "Algorithms" (resolve) and
//! "Failure modes".

gx_alloc::install!();

use gx_state::store::{ObjRef, n4, n8};
use gx_state::zone::{self, Pos};

/// An empty store resolves nothing, not even the all-zero ObjRef (CR 400.7).
#[test]
fn empty_store_resolves_nothing() {
    let armed = gx_alloc::check::arm();
    let st = n4::Store::EMPTY;
    assert_eq!(st.resolve(ObjRef::NONE), None);
    assert_eq!(
        st.resolve(ObjRef {
            slot: 3,
            incarnation: 1
        }),
        None
    );
    assert_eq!(
        st.resolve(ObjRef {
            slot: 9999,
            incarnation: 1
        }),
        None
    );
    assert_eq!(armed.disarm(), 0);
}

/// A created object resolves at its incarnation; after a zone move the old
/// reference fails and the new one resolves (CR 400.7, 608.2b).
#[test]
fn stale_reference_fails_after_a_zone_move() {
    let armed = gx_alloc::check::arm();
    let mut st = n4::Store::EMPTY;
    let a = st
        .create(7, 100, 0, 1, zone::battlefield(4), Pos::Bottom)
        .unwrap();
    assert_eq!(
        a,
        ObjRef {
            slot: 7,
            incarnation: 1
        }
    );
    assert_eq!(st.resolve(a), Some(7));
    let b = st
        .zone_move(
            7,
            zone::battlefield(4),
            zone::graveyard(1),
            Pos::Top,
            zone::Cause::Destroy,
        )
        .unwrap();
    assert_eq!(st.resolve(a), None);
    assert_eq!(st.resolve(b), Some(7));
    assert_eq!(b.incarnation, 2);
    assert_eq!(st.obj(7), Some(b));
    assert_eq!(armed.disarm(), 0);
}

/// A token that ceased to exist resolves to nothing, and its slot is reused
/// at a higher incarnation, so a reference to the token stays stale (CR 111.7, 400.7).
#[test]
fn reused_slot_never_resolves_an_old_reference() {
    let armed = gx_alloc::check::arm();
    let mut st = n8::Store::EMPTY;
    let bf = zone::battlefield(8);
    let tok = st.create(0, 5, 0, 2, bf, Pos::Bottom).unwrap();
    let gone = st
        .zone_move(0, bf, zone::NONE, Pos::Top, zone::Cause::Cease)
        .unwrap();
    assert_eq!(st.resolve(tok), None);
    assert_eq!(st.resolve(gone), None);
    assert_eq!(st.alloc_slot(), Some(0));
    let again = st.create(0, 6, 0, 3, bf, Pos::Bottom).unwrap();
    assert!(again.incarnation > tok.incarnation);
    assert_eq!(st.resolve(tok), None);
    assert_eq!(st.resolve(again), Some(0));
    assert_eq!(armed.disarm(), 0);
}

/// The incarnation skips 0 when it wraps, so an all-zero ObjRef never
/// resolves (01, "Failure modes": wrap at 65,536 moves).
#[test]
fn incarnation_wrap_skips_zero() {
    assert_eq!(zone::next_incarnation(0), 1);
    assert_eq!(zone::next_incarnation(41), 42);
    assert_eq!(zone::next_incarnation(u16::MAX), 1);
}
