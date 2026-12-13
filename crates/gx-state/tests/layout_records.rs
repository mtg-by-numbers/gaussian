//! Layout tests for the hot records: sizes, field offsets and the pointer-free
//! `Copy` rule.
//!
//! Design: docs/hld/01-store-identity-zones.md, "Records" (D8, D20);
//! docs/hld/14-speed-alloc.md, "Hot-region layout".

gx_alloc::install!();

use core::mem::{offset_of, size_of};
use gx_state::store::d01_store_identity_zones::{CounterCell, Header, Lki, Seat, Slot};
use gx_state::store::d03_events_journal::Event;
use gx_state::store::{Derived, ObjRef, Store, n4, n8};
use gx_state::zone::ZoneHeader;

/// A slot is one 64-byte line; its physical fields (D20) sit where slot.toml puts them.
#[test]
fn slot_is_one_line_with_physical_fields_in_place() {
    assert_eq!(size_of::<Slot>(), 64);
    assert_eq!(offset_of!(Slot, incarnation), 0);
    assert_eq!(offset_of!(Slot, card), 2);
    assert_eq!(offset_of!(Slot, face), 4);
    assert_eq!(offset_of!(Slot, zone), 5);
    assert_eq!(offset_of!(Slot, bits_owner), 6);
    assert_eq!(offset_of!(Slot, known), 7);
    assert_eq!(offset_of!(Slot, status), 8);
    assert_eq!(offset_of!(Slot, counters_0), 24);
    assert_eq!(offset_of!(Slot, origin), 56);
    assert_eq!(offset_of!(Slot, cmdr), 58);
    assert_eq!(offset_of!(Slot, ctl_base), 59);
}

/// The store header is the store's first line; seat records are 96 B (01, 13).
#[test]
fn header_and_seat_records_are_pinned() {
    assert_eq!(size_of::<Header>(), 64);
    assert_eq!(offset_of!(Header, rng), 8);
    assert_eq!(offset_of!(Header, next_ts), 40);
    assert_eq!(offset_of!(Header, batch_next), 44);
    assert_eq!(size_of::<Seat>(), 96);
    assert_eq!(offset_of!(Seat, life), 76);
    assert_eq!(offset_of!(Seat, flags), 88);
    assert_eq!(offset_of!(Seat, team), 89);
    assert_eq!(offset_of!(Store<4, 640>, header), 0);
    assert_eq!(offset_of!(n4::Store, seats), 64);
    assert_eq!(offset_of!(n8::Store, seats), 64);
}

/// LKI records copy one 56-byte `chars` entry (D17); event rows are 16 B (03).
#[test]
fn lki_event_counter_and_zone_records_are_pinned() {
    assert_eq!(size_of::<Lki>(), 72);
    assert_eq!(offset_of!(Lki, chars_copy), 16);
    assert_eq!(size_of::<Event>(), 16);
    assert_eq!(size_of::<CounterCell>(), 12);
    assert_eq!(size_of::<ZoneHeader>(), 4);
    use gx_state::store::d11_copy_faces::Patch;
    assert_eq!(size_of::<Patch>(), 24);
    assert_eq!(offset_of!(Patch, parent), 0);
    assert_eq!(offset_of!(Patch, refs), 1);
    assert_eq!(offset_of!(Patch, template), 2);
    assert_eq!(offset_of!(Patch, power), 4);
    assert_eq!(offset_of!(Patch, toughness), 6);
    assert_eq!(offset_of!(Patch, flags), 8);
    assert_eq!(offset_of!(Patch, reserve), 9);
}

/// An ObjRef is 4 bytes, slot then incarnation, the same bytes as its u32
/// form (01, "Decisions": object identity, CR 400.7).
#[test]
fn objref_is_four_bytes_slot_first() {
    assert_eq!(size_of::<ObjRef>(), 4);
    assert_eq!(offset_of!(ObjRef, slot), 0);
    assert_eq!(offset_of!(ObjRef, incarnation), 2);
    let r = ObjRef {
        slot: 0x1234,
        incarnation: 0xABCD,
    };
    assert_eq!(r.to_u32(), 0xABCD_1234);
    assert_eq!(ObjRef::from_u32(r.to_u32()), r);
    assert_eq!(ObjRef::NONE.to_u32(), 0);
}

fn is_plain<T: Copy + Send + Sync + 'static>() {}

/// The store and `derived` are plain `Copy` data with no borrowed parts, so
/// a fork is two `memcpy`s (D1, D17); building and copying them allocates nothing.
#[test]
fn buffers_are_pointer_free_copy() {
    is_plain::<Store<4, 640>>();
    is_plain::<Store<8, 1280>>();
    is_plain::<Derived<4, 640>>();
    is_plain::<Derived<8, 1280>>();
    let armed = gx_alloc::check::arm();
    let a = std::hint::black_box(n4::Store::EMPTY);
    let b = a;
    assert!(a == b);
    let d = std::hint::black_box(n4::Derived::ZERO);
    assert_eq!(d.chars.len(), 56 * 640);
    assert_eq!(armed.disarm(), 0);
}
