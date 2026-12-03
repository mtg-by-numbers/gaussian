//! `ce`'s dynamic static conditions (CR 611.3a, 604.1): a static ability
//! whose condition reads board state, not a designation, tested once per
//! layer build ([`super::static_cond`] codes from `DYNAMIC` on).
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md) ("Where effects
//! live"). The refresh learns of every change a dynamic condition reads
//! from `ce`'s quiet rule and `derive`'s pull (`Program::has_dynamic_static_conds`).

use super::part::static_cond;
use crate::derive::Facts;
use gx_state::event::emit::commander;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, status};

/// Packs `CeEntry.reserve` for a walk-time static condition
/// (`CITYS_BLESSING` or `CONTROLS_AT_LEAST`, CR 611.3a, 702.131c): the low
/// byte is the condition code; for `CONTROLS_AT_LEAST`, the high byte is the
/// static's printed index `idx` (0 otherwise). Returns `0` for every other
/// code.
#[inline]
pub(super) fn walk_reserve(code: u8, idx: u8) -> u16 {
    match code {
        static_cond::CITYS_BLESSING => u16::from(code),
        static_cond::CONTROLS_AT_LEAST => u16::from(code) | (u16::from(idx) << 8),
        _ => 0,
    }
}

/// Whether dynamic condition `code` with argument `arg`
/// (`Program::static_cond_arg`) holds for the static whose source is `slot`
/// (slot index `si`) now (CR 611.3a). An unknown code holds.
///
/// `SOURCE_UNTAPPED`: the source is untapped (CR 110.5). `CONTROLS_AT_LEAST`:
/// kept by `ce` and decided inside the layer walk (`chars::Walk::live`) after
/// layer 4 so it reads walked card types and layer-2 control (CR 611.3a,
/// 613.1b, 613.1d, 702.26b). `CONTROLS_COMMANDER`: the source's controller
/// controls a commander it owns ([`controls_commander`]). `LIFE_AT_LEAST`:
/// the source's controller has at least `arg.1` life (CR 119.1). Neither
/// reads a fact the layers change (control is the store's, which follows
/// layer 2), so both are exact here. `UNLESS_OTHER_POWER`: never holds here;
/// combat reads it at declaration (CR 508.1c, 509.1b).
#[cold]
#[inline(never)]
pub(super) fn dynamic_holds(
    f: &Facts<'_>,
    si: usize,
    slot: &Slot,
    code: u8,
    arg: (u16, u8),
) -> bool {
    let _ = si;
    match code {
        static_cond::SOURCE_UNTAPPED => slot.status & status::TAPPED == 0,
        static_cond::CONTROLS_AT_LEAST => true,
        static_cond::CONTROLS_COMMANDER => controls_commander(f, slot.controller()),
        static_cond::LIFE_AT_LEAST => f
            .seats
            .get(usize::from(slot.controller()))
            .is_some_and(|s| s.life >= i32::from(arg.1)),
        // `UNLESS_OTHER_POWER`: combat checks it when a creature is declared
        // (CR 508.1c, 509.1b, 613.4c), so the static is never an entry and its
        // `Rule` parts never set a rule bit.
        static_cond::UNLESS_OTHER_POWER => false,
        _ => true,
    }
}

/// Whether seat `ctl` controls a commander it owns (CR 611.3a, 903.3): a
/// phased-in battlefield slot (CR 702.26b) whose controller and owner are
/// `ctl`, with a commander marker and neither a token nor a copy (13
/// "Commander marker", as `gx-core::control::commander::from_command`).
fn controls_commander(f: &Facts<'_>, ctl: u8) -> bool {
    let bf = zone::battlefield(f.n);
    let made = status::PHASED_OUT | status::TOKEN | status::COPY;
    f.slots.iter().take(f.slot_high).any(|s| {
        s.zone == bf
            && s.status & made == 0
            && s.controller() == ctl
            && s.owner() == ctl
            && commander::index_of(s.cmdr).is_some()
    })
}
