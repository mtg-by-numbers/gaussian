//! `gx-compile::layout::counters`: the marker bits and row helpers of a
//! counters-put trigger (`TriggerEvent::CountersPut`, CR 603.2, 122.1a).
//!
//! `gx-prog` has no `On` for counters, so the row keeps `On::Enter` as an
//! inert carrier and these `this` bits name the event and the counter kind;
//! `gx-view::trig_index` maps them to `K::AddCounters` and its qualifier.
//! `MINUS` and `ONCE` reuse the damage row's `PER_RECIPIENT` bit and the batch
//! bit on a row `THIS` marks as counters: no such row is damage or a batch.

use crate::filter::Refusal;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::Counter;

/// This event is counters being put, not damage.
pub const THIS: u8 = 0x10;
/// The counter is -1/-1; clear for +1/+1 (CR 122.1a).
pub const MINUS: u8 = 0x20;
/// "This ability triggers only once each turn" (CR 603.2h).
pub const ONCE: u8 = 0x40;
/// The event is the last counter of the kind being removed, not a placement
/// (CR 603.2, 122.1, 702.63a); the kind is always time.
pub const LAST: u8 = 0x80;

/// Whether `ev` is a counters row, refusing the shapes the engine cannot run:
/// a batch (the front strips the subject batch) and a count above one.
pub(super) fn marks(ev: &TriggerEvent, batch: bool, nth: Option<u8>) -> Result<bool, Refusal> {
    let counters = matches!(
        ev,
        TriggerEvent::CountersPut { .. } | TriggerEvent::LastCounterRemoved { .. }
    );
    if counters && batch {
        return Err("engine:batch counters trigger".into());
    }
    if counters && nth.is_some_and(|n| n != 1) {
        return Err("engine:counters trigger limit".into());
    }
    if matches!(
        ev,
        TriggerEvent::CountersPut { counter, .. }
            if !matches!(counter, Counter::PlusOne | Counter::MinusOne)
    ) {
        return Err("engine:counters trigger kind".into());
    }
    Ok(counters)
}

/// The `this` marker bits of a counters row: the event, the counter kind and
/// the once-each-turn mark (CR 603.2h, 122.1a).
pub(super) fn this_bits(counter: Counter, nth: Option<u8>) -> u8 {
    let mut this = THIS;
    if counter == Counter::MinusOne {
        this |= MINUS;
    }
    if nth.is_some() {
        this |= ONCE;
    }
    this
}

/// The `this` marker bits of a last-removal row: the event and the once mark.
pub(super) fn last_bits(nth: Option<u8>) -> u8 {
    THIS | LAST | if nth.is_some() { ONCE } else { 0 }
}
