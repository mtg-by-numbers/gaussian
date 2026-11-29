//! The generated records and event tables match their specs: a spec change that
//! breaks the code using them fails here (tools/gen, docs/hld/layouts, docs/hld/spec).

gx_alloc::install!();

use core::mem::size_of;
use gx_state::event::{EventKind, WRITES, facet};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d03_events_journal::Event;

#[test]
fn slot_is_one_line() {
    assert_eq!(size_of::<Slot>(), 64);
    assert_eq!(Slot::SIZE, 64);
    assert_eq!(Slot::ZERO.incarnation, 0);
}

#[test]
fn event_row_is_sixteen_bytes() {
    assert_eq!(size_of::<Event>(), 16);
}

#[test]
fn zone_move_writes_zone_and_incarnation() {
    let w = WRITES[EventKind::ZoneMove as usize];
    assert_ne!(w, 0);
    assert_eq!(w, EventKind::ZoneMove.writes());
    assert_ne!(w & facet::ZONE, 0);
    assert_ne!(w & facet::INCARNATION, 0);
    assert_eq!(
        EventKind::from_u8(EventKind::ZoneMove as u8),
        Some(EventKind::ZoneMove)
    );
}
