//! `gx-view::trig_index::last`: the event and qualifier a counters row hears
//! (CR 603.2, 122.1a; `gx-compile::layout::counters` carries the same marker
//! values). A placement row hears `AddCounters` of +1/+1 or -1/-1; the
//! last-removal row (CR 702.63a) hears `RemoveCounters` of time counters.

use super::counters;
use crate::sba_cand::counter;
use gx_state::event::EventKind;

/// The row marks a removal that leaves no time counter, not a placement.
pub const LAST: u8 = 0x80;

/// The event kind and counter id the counters row with marker byte `this` hears.
pub(super) fn hears(this: u8) -> (EventKind, u8) {
    if this & LAST != 0 {
        return (EventKind::RemoveCounters, counter::TIME);
    }
    let id = if this & counters::MINUS != 0 {
        counter::MINUS_ONE
    } else {
        counter::PLUS_ONE
    };
    (EventKind::AddCounters, id)
}
