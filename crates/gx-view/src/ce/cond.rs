//! `ce`'s dynamic static conditions (CR 611.3a, 604.1): a static ability
//! whose condition reads board state, not a designation, tested once per
//! layer build ([`super::static_cond`] codes from `DYNAMIC` on) or carried in
//! `CeEntry.reserve` for the layer walk (`chars::Walk::live`).
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md) ("Where effects
//! live"). The refresh learns of every change a dynamic condition reads from
//! `ce`'s per-build `DYN_CODES` header byte and `derive::dynamic`.

use super::part::static_cond;
use crate::derive::Facts;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::status;

/// Packs `CeEntry.reserve` for a walk-time static condition
/// (`CITYS_BLESSING`, `CONTROLS_AT_LEAST`, `CONTROLS_COMMANDER`,
/// `LIFE_AT_LEAST` or `LIFE_OVER_START`, CR 611.3a, 613.1b, 702.131c): the low
/// byte is the condition code; for `CONTROLS_AT_LEAST`, `LIFE_AT_LEAST` and
/// `LIFE_OVER_START`, the high byte is the static's printed index `idx` (0
/// otherwise). Returns `0` for every other code.
#[inline]
pub(super) fn walk_reserve(code: u8, idx: u8) -> u16 {
    match code {
        static_cond::CITYS_BLESSING
        | static_cond::CONTROLS_COMMANDER
        | static_cond::DURING_YOUR_TURN => u16::from(code),
        static_cond::CONTROLS_AT_LEAST
        | static_cond::LIFE_AT_LEAST
        | static_cond::LIFE_OVER_START => u16::from(code) | (u16::from(idx) << 8),
        _ => 0,
    }
}

/// Whether the controller of `slot`'s host holds the monarch designation
/// (CR 726.2, 726.3): `None` with no host (unattached, or gone, CR 400.7).
#[cold]
#[inline(never)]
fn host_monarch(f: &Facts<'_>, slot: &Slot) -> Option<bool> {
    let host = f.slots.get(f.resolve(slot.attached)?)?;
    let bit = 1u8 << gx_state::event::designation::MONARCH;
    let seat = f.seats.get(usize::from(host.controller()))?;
    Some(seat.designations & bit != 0)
}

/// Whether dynamic condition `code` with argument `arg`
/// (`Program::static_cond_arg`) holds for the static whose source is `slot`
/// (slot index `si`) now (CR 611.3a). An unknown code holds.
///
/// `SOURCE_UNTAPPED`: the source is untapped (CR 110.5). `SOURCE_ATTACKING`:
/// the source is attacking (CR 506.4). `CONTROLS_AT_LEAST`,
/// `CONTROLS_COMMANDER`, `LIFE_AT_LEAST` and `LIFE_OVER_START`: kept by `ce`
/// via [`walk_reserve`] and decided inside the layer walk (`chars::Walk::live`)
/// because the store controller only follows layer 2 after `follow::sync`
/// runs — during the `ce` build the store controller still holds pre-layer-2
/// control, so reading it here would disagree with layer-2 control effects
/// (CR 611.3a, 613.1b, 613.1d, 702.26b, 903.3, 119.1). `UNLESS_OTHER_POWER`:
/// never holds here; combat reads it at declaration (CR 508.1c, 509.1b).
/// `HOST_CONTROLLER_MONARCH` and `HOST_CONTROLLER_NOT_MONARCH`: the monarch
/// designation of the seat controlling the source's host, from the store
/// controller (which follows layer 2 at every state-based check, CR 613.1b).
#[cold]
#[inline(never)]
pub(super) fn dynamic_holds(
    f: &Facts<'_>,
    si: usize,
    slot: &Slot,
    code: u8,
    arg: (u16, u8),
) -> bool {
    let _ = (f, si, arg);
    match code {
        static_cond::SOURCE_UNTAPPED => slot.status & status::TAPPED == 0,
        // CR 506.4: an attacking creature until it is removed from combat.
        static_cond::SOURCE_ATTACKING => slot.status & status::ATTACKING != 0,
        static_cond::CONTROLS_AT_LEAST
        | static_cond::CONTROLS_COMMANDER
        | static_cond::LIFE_AT_LEAST
        | static_cond::LIFE_OVER_START
        | static_cond::DURING_YOUR_TURN => true,
        // CR 726.2, 611.3a: the host's controller against the monarch.
        static_cond::HOST_CONTROLLER_MONARCH => host_monarch(f, slot) == Some(true),
        static_cond::HOST_CONTROLLER_NOT_MONARCH => host_monarch(f, slot) == Some(false),
        // `UNLESS_OTHER_POWER`: combat checks it when a creature is declared
        // (CR 508.1c, 509.1b, 613.4c), so the static is never an entry and its
        // `Rule` parts never set a rule bit.
        static_cond::UNLESS_OTHER_POWER => false,
        _ => true,
    }
}
