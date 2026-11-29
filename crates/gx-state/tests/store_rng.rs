//! The store header's `rng` bytes hold the game's generator, read and written
//! by value (the store is packed).
//!
//! Design: docs/hld/01-store-identity-zones.md, "store header";
//! docs/hld/03-events-journal.md (rng); D5 (`Chance` events).

gx_alloc::install!();

use gx_state::rng::Xoshiro256;
use gx_state::store::n4;

/// An unseeded store has no generator; a seeded one round-trips through the
/// header and continues the same sequence (no ambient randomness).
#[test]
fn header_rng_round_trips_by_value() {
    let armed = gx_alloc::check::arm();
    let mut st = n4::Store::EMPTY;
    assert!(st.rng().is_none());
    let mut r = Xoshiro256::from_seed(7);
    st.set_rng(&r);
    let mut back = st.rng().unwrap();
    assert_eq!(back.next_u64(), r.next_u64());
    st.set_rng(&back);
    assert_eq!(st.header().rng, back.to_bytes());
    assert_eq!(armed.disarm(), 0);
}

/// The undo mark buffer region is the journal's `MarkBuffer`, empty in a new store (D6).
#[test]
fn empty_store_holds_an_empty_mark_buffer() {
    let st = n4::Store::EMPTY;
    let mb = st.mark_buffer;
    assert!(mb == gx_state::journal::MarkBuffer::ZERO);
    assert_eq!(core::mem::size_of_val(&mb), 4_160);
}
