//! `gx-core::act::lki::card`: the slot a departed card's LKI entry belongs to.
//!
//! The commander marker is store state, never a copiable value (CR 903.3,
//! 903.3a, 707.2): it lives on the card's slot and a zone change keeps it
//! (`gx-state::zone`). A filter's commander atom reads the slot, so a departed
//! commander needs its slot back from an LKI row alone.

use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d06_layers::ChEntry;

/// The slot a departed object's LKI entry belongs to, when that object is a
/// physical card (CR 903.3): a card's slot keeps its `cmdr` marker through
/// every zone change (110.2a, 400.7) and is never left by the card while it
/// exists, so a departed commander still reads its marker. A token or copy
/// sets no `status::CARD` signature bit and names no slot, so its row never
/// answers a slot-read filter (CR 903.3a, 707.2).
pub(crate) fn lki_card_slot<'a>(slots: &'a [Slot], ch: &ChEntry, obj: u32) -> Option<&'a Slot> {
    let card = 1u128 << (gx_prog::filter::sig::STATUS + gx_prog::filter::status::CARD);
    (obj >= crate::exec::SEAT_LIMIT && u128::from_le_bytes(ch.signature) & card != 0)
        .then(|| slots.get(usize::from(ObjRef::from_u32(obj).slot)))
        .flatten()
}
