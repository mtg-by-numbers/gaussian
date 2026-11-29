//! The CR 903.9b rules entries of `repl_index` (13 "903.9b return"): one
//! per commander outside the command zone. No entry, and no cost beyond one
//! byte test per slot in the rebuild, in a game without commanders.

use super::{Build, NIL, ReplDef, class, entry_of, filter, flags, qual, routine};
use crate::derive::DeriveError;
use gx_state::event::EventKind;
use gx_state::store::ObjRef;
use gx_state::zone::{self, ZoneClass, status};

/// The zone-move classes of CR 903.9b: to a hand or a library, from the
/// battlefield or from any other zone.
pub const COMMANDER_ZQ: u16 = 1 << ZoneClass::LeaveHand as u16
    | 1 << ZoneClass::LeaveLibrary as u16
    | 1 << ZoneClass::ToHand as u16
    | 1 << ZoneClass::ToLibrary as u16;

/// The 903.9b rules entry of one commander (13 "903.9b return"): a
/// `ZoneMove` of the commander itself to a hand or a library may go to the
/// command zone instead. Optional (the decider applies or declines it), sourced
/// by the rules, ordered with every other replacement (CR 616.1e).
pub const fn commander_def() -> ReplDef {
    ReplDef {
        kind: EventKind::ZoneMove,
        zq: COMMANDER_ZQ,
        qualifier: qual::ANY,
        class: class::OTHER,
        flags: flags::OPTIONAL | flags::RULES,
        routine: routine::code(
            routine::REDIRECT,
            gx_state::event::cast_zone::COMMAND as u16,
        ),
        affected: filter::SELF,
        source: filter::ANY,
    }
}

/// Whether `slot` is a commander outside the command zone (CR 903.9b): a
/// card with the owner's commander marker; a token or a copy never has one
/// (13 "Commander marker", D20).
pub fn commander_here(slot: &gx_state::store::d01_store_identity_zones::Slot, n: usize) -> bool {
    gx_state::event::emit::commander::index_of(slot.cmdr).is_some()
        && slot.zone != zone::NONE
        && slot.zone != zone::command(n)
        && slot.status & (status::TOKEN | status::COPY) == 0
}

/// Adds the 903.9b entry of the commander in slot `si`.
pub(super) fn add(
    b: &mut Build<'_>,
    slot: &gx_state::store::d01_store_identity_zones::Slot,
    si: usize,
) -> Result<(), DeriveError> {
    let src = ObjRef {
        slot: si as u16,
        incarnation: slot.incarnation,
    }
    .to_u32();
    let def = commander_def();
    b.add(&entry_of(&def, src, NIL), def.zq, Some(si))
}
