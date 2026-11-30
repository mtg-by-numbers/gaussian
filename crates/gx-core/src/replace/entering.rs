//! `gx-core::replace::entering`: an Aura spell's `Attach` in its entering
//! batch (05 "Resolve"; CR 608.3c, 603.6a; REVIEW-main-f7b03ba F5).

use gx_state::event::{EmitStore, Event};

use super::{Rows, slot_of};

/// Whether `Attach` row `at` can be emitted (CR 608.3c, REVIEW-main-f7b03ba
/// F5): its object is live now, or it is the one the `ZoneMove` right
/// before it makes on the battlefield (an Aura spell entering attached). A
/// move that was replaced elsewhere or dropped leaves nothing to attach:
/// the row goes. Cost: a slot lookup per `Attach` row, nothing for others.
pub(super) fn attach_holds<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &Rows,
    at: usize,
    ev: &Event,
) -> bool {
    if slot_of(g, ev.a).is_some() {
        return true;
    }
    // The one definition of "the move before it makes the object" is
    // `Regions::makes` (CR 608.3c).
    let prev = at.checked_sub(1).and_then(|i| rows.ev.get(i));
    g.regions().makes(prev, ev.a)
}
