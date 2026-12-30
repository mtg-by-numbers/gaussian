//! The capacity stalls of the trigger tables, each by its own name (#4865).

use super::*;

fn full(what: Capacity, need: u32) -> EmitError {
    EmitError::Capacity(CapacityExceeded {
        what,
        need,
        free: 0,
    })
}

/// The stalls of each trigger table, by name (#4865).
pub(super) fn trig_full() -> EmitError {
    full(Capacity::TrigRecords, 1)
}
pub(super) fn pend_full() -> EmitError {
    full(Capacity::Pending, 1)
}
pub(super) fn delayed_full() -> EmitError {
    full(Capacity::Delayed, 1)
}
pub(in crate::event::emit) fn lki_full(need: u32) -> EmitError {
    full(Capacity::Lki, need)
}
pub(super) fn hold_full() -> EmitError {
    full(Capacity::GroupHold, 1)
}
pub(super) fn word_full() -> EmitError {
    full(Capacity::FreeWords, 1)
}
