//! The last-removal row (CR 603.2, 122.1, 702.63a): "when the last time
//! counter is removed from this permanent". The entry hears `RemoveCounters`
//! of the time kind (`gx_view::trig_index`; a counters row is the only entry
//! on that event). It fires for the removal that leaves the object with no
//! counter of the kind, whatever removed it; an object that leaves the
//! battlefield with counters on it is never a removal. The store is already
//! written when the observe step runs (08 "Observe"), so the count left is
//! read from it.

use super::slot_of;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_view::sba_cand::{counter, counters_in};

/// Whether a counters row of kind `qualifier` hears `ev`: the counter kind it
/// names matches (never a step id, CR 122.1a), and a removal is one that
/// leaves its object none (CR 702.63a); an entry of no kind hears every
/// removal (CR 122.6). Any other event passes.
pub(super) fn heard<G: EmitStore + ?Sized>(g: &mut G, ev: &Event, qualifier: u8) -> bool {
    let kind = gx_state::event::emit::kind_of(ev.kind);
    if !matches!(kind, Some(K::AddCounters | K::RemoveCounters)) {
        return true;
    }
    if qualifier != 0 && ev.c() & 0xff != u32::from(qualifier) {
        return false;
    }
    kind != Some(K::RemoveCounters) || qualifier == 0 || leaves_none(g, ev)
}

/// Whether the `RemoveCounters` row `ev` is a removal that leaves its object
/// no time counter.
pub(super) fn leaves_none<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> bool {
    // A seat's counters are never an object's (an object row names the remover).
    if ev.a == 0 || ev.c() >> 8 == 0 {
        return false;
    }
    // Engine point (CR 603.2, 702.63a): every removal counts, not only the last.
    if gx_state::mutant::on("last-counter-fires-each-removal") {
        return true;
    }
    let Some(si) = slot_of(g, ev.a) else {
        return false;
    };
    let r = g.regions();
    r.slots
        .get(si)
        .is_some_and(|s| counters_in(r.counter_spill, s, counter::TIME) == 0)
}
