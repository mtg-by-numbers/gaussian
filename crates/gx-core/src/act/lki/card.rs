//! `gx-core::act::lki::card`: slot lookup for departed LKI filter candidates.
//!
//! Commander-ness is snapshotted directly into `ChEntry.signature` (`status`
//! bit 15, signature bit 79; CR 903.3, 903.3a, 707.2) so every LKI capture
//! carries it across library `Shuffle` (which swaps physical slots) and owner
//! `SeatLeaves` (which zeroes slots; CR 608.2h, 800.4a). Returning `None`
//! causes `gx_view::chars::candidate` to read the snapshotted bit instead of
//! dereferencing live `slots[obj.slot]`.

use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d06_layers::ChEntry;

/// Always `None`: departed LKI entries read their snapshotted commander status
/// bit in `ChEntry.signature` (`gx_view::chars::candidate` with `slot: None`)
/// rather than dereferencing a live slot that `Shuffle` or `SeatLeaves` may
/// have reassigned or zeroed (CR 903.3, 608.2h, 800.4a).
pub(crate) fn lki_card_slot<'a>(_slots: &'a [Slot], _ch: &ChEntry, _obj: u32) -> Option<&'a Slot> {
    None
}
