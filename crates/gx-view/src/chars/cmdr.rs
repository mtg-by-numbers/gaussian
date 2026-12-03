//! `gx-view::chars::cmdr`: whether a slot's object is a commander (CR 903.3),
//! the one rule a filter's commander atom reads.
//!
//! The commander designation is store state, never a characteristic: the
//! slot's `cmdr` marker (13 "Commander marker", D20), which a zone change
//! keeps. It is not a copiable value (CR 903.3a, 707.2), so a token or a copy
//! never is a commander, and the marker travels with the card the seat
//! designated. A filter reads it only when it holds an
//! [`atom::COMMANDER`] atom: one bit test, no slot byte.
//!
//! Design: [13-multiplayer.md](../../../../docs/hld/13-multiplayer.md);
//! [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md)
//! ("Filter form"); rules: [903](../../../../docs/rules/903-commander.md).

use gx_prog::filter as pf;
use gx_state::event::emit::commander;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::status;

/// Whether `slot` is a commander (CR 903.3): its marker names a commander and
/// it is neither a token (CR 111.1) nor a copy (CR 903.3a, 707.2).
pub fn is_commander(slot: &Slot) -> bool {
    commander::index_of(slot.cmdr).is_some() && slot.status & (status::TOKEN | status::COPY) == 0
}

/// Whether `slot` passes a filter's [`atom::COMMANDER`] atom: [`is_commander`],
/// read only for a filter `f` that holds the atom (one bit test, no slot byte
/// otherwise).
pub fn commander_of(slot: &Slot, f: &pf::Filter) -> bool {
    f.reads_commander() && is_commander(slot)
}
