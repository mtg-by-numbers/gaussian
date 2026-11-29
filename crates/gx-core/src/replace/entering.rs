//! `gx-core::replace::entering`: an Aura spell's `Attach` in its entering
//! batch (05 "Resolve"; CR 608.3c, 603.6a; REVIEW-main-f7b03ba F5).

use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::zone;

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
    let me = ObjRef::from_u32(ev.a);
    let Some(mv) = at.checked_sub(1).and_then(|i| rows.ev.get(i)) else {
        return false;
    };
    let from = ObjRef::from_u32(mv.a);
    let bf = zone::battlefield(g.regions().n);
    mv.event_kind() == Some(K::ZoneMove)
        && from.slot == me.slot
        && zone::next_incarnation(from.incarnation) == me.incarnation
        && zone::unpack_dest(mv.c()).0 == bf
}
