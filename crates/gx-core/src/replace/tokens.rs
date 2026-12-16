//! Token creations under a count replacement (CR 614.1a, 111.1): "twice that
//! many tokens" is `routine::REPEAT` on a creation row. Each copy is a new
//! object, so it takes a free slot past every slot the batch already holds.
//! No free slot left is a capacity stall ([`ReplError::Staging`]), never a
//! wrong board.

use super::{ReplError, Rows};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::free_scan;
use gx_state::zone::Cause;

use super::result;

/// A copy of creation row `ev` with a slot of its own (the low half of `a`
/// is the slot, the high half the card).
pub(super) fn fresh_slot<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &Rows<'_>,
    ev: Event,
) -> Result<Event, ReplError> {
    let floor = rows
        .rows()
        .iter()
        .filter(|r| r.event_kind() == Some(K::ZoneMove) && r.cause == Cause::Create as u8)
        .map(|r| (r.a & 0xFFFF) as usize + 1)
        .max()
        .unwrap_or(0);
    let r = g.regions();
    let slot = free_scan::first_set_from(r.free, floor, r.slots.len()).ok_or(ReplError::Staging)?;
    Ok(ev.with_a((ev.a & 0xFFFF_0000) | slot as u32))
}

/// `routine::REPEAT` on row `at`: `arg` copies of the event in its place
/// (CR 614.1a). A token creation's copies each take a fresh slot.
pub(super) fn repeat<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    at: usize,
    arg: u16,
) -> Result<u8, ReplError> {
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let create = ev.event_kind() == Some(K::ZoneMove) && ev.cause == Cause::Create as u8;
    for _ in 1..arg.max(1) {
        let copy = if create { fresh_slot(g, rows, ev)? } else { ev };
        rows.insert_child(at, copy)?;
    }
    Ok(result::INSTEAD)
}
