//! `gx-core::trigger::program::control_change`: CR 603.10d look-back matching.

use super::{Seen, seat_ok, slot_of};
use gx_prog::filter as pf;
use gx_prog::spell::{On, Trigger, seat};
use gx_state::event::{EmitStore, EventKind as K};
use gx_state::store::d01_store_identity_zones::Slot;

/// Engine point (CR 603.10d): read the new controller instead of looking back.
pub(crate) fn reads_new_controller() -> bool {
    gx_state::mutant::on("control-change-reads-new-controller")
}

/// Matches `from` (prior) and `to` (new) relations for `On::ControlChange` (CR 603.10d).
#[cold]
#[inline(never)]
pub(super) fn seats_ok<G: EmitStore + ?Sized>(
    g: &mut G,
    t: &Trigger<'_>,
    at: &Seen<'_>,
    ctl: u8,
) -> bool {
    if t.on != On::ControlChange {
        return false;
    }
    let (from_rel, to_rel, to) = (
        t.seat & seat::RELATION,
        (t.seat & seat::TO_MASK) >> seat::TO_SHIFT,
        at.ev.seat(),
    );
    if !seat_ok(to_rel, to, ctl) {
        return false;
    }
    if to_rel == seat::YOU {
        return from_rel != seat::YOU;
    }
    let from = if reads_new_controller() {
        Some(to)
    } else {
        slot_of(g, at.subject)
            .and_then(|si| g.regions().slots.get(si))
            .map(|s| s.controller())
    };
    from.is_some_and(|f| seat_ok(from_rel, f, ctl))
}

/// Sets `c`'s controller bits to the pre-fold store controller on look-back (CR 603.10d).
pub(super) fn prior_controller(
    c: &mut pf::Candidate,
    slot: Option<&Slot>,
    t: &Trigger<'_>,
    at: &Seen<'_>,
) {
    let look_back = t.on == On::ControlChange
        && at.ev.event_kind() == Some(K::ControlChange)
        && (t.seat & seat::TO_MASK) != seat::TO_YOU
        && !reads_new_controller();
    if let Some(prior) = look_back.then(|| slot.map(|s| s.controller())).flatten() {
        c.sig = (c.sig & !(0xFFu128 << pf::sig::CTL)) | ((1u128 << (prior & 7)) << pf::sig::CTL);
    }
}
