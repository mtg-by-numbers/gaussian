//! `gx-core::replace::entering`: rows of an entering batch that name the
//! object a `ZoneMove` makes (05 "Resolve"; CR 608.3c, 603.6a, 614.1c,
//! 122.6; REVIEW-main-f7b03ba F5): an Aura spell's `Attach`, an entering
//! permanent's own `AddCounters` (`crate::act::entering`).

use gx_state::event::{EmitStore, Event};

use super::{Rows, slot_of};

/// Whether `Attach` (or object `AddCounters`) row `at` can be emitted (CR
/// 608.3c, 614.1c, REVIEW-main-f7b03ba F5): its object is live now, or it
/// is the one the nearest `ZoneMove` of its slot before it makes on the
/// battlefield (an Aura spell entering attached, a permanent entering with
/// counters). A move that was replaced elsewhere or dropped leaves nothing
/// to name: the row goes. Cost: a slot lookup per such row, nothing for
/// others.
pub(super) fn attach_holds<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &Rows<'_>,
    at: usize,
    ev: &Event,
) -> bool {
    if slot_of(g, ev.a).is_some() {
        return true;
    }
    // The one definition of "the move before it makes the object" is
    // `Regions::makes`, read from the nearest move of the slot
    // (`act::entering::made`; CR 608.3c).
    crate::act::entering::made(g, rows.rows(), at, ev.a)
}

/// The controller the object `v` will have when it is the one a `ZoneMove` of
/// the batch `staged` makes (an entering permanent's `AddCounters`; CR 614.1c,
/// 110.2a), `None` for any other object.
pub(super) fn made_seat<G: EmitStore + ?Sized>(g: &mut G, staged: &[Event], v: u32) -> Option<u8> {
    let at = staged.len();
    (at > 0 && crate::act::entering::made(g, staged, at, v))
        .then(|| crate::act::entering::chosen::chooser_in(g, staged, at, v))
        .flatten()
}
