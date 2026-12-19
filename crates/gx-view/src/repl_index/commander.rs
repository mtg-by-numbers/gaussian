//! The CR 903.9b rules entries of `repl_index` (13 "903.9b return"): one
//! per commander outside the command zone. No entry, and no cost beyond one
//! test per rebuild ([`game_has`]), in a game without commanders.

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
/// command zone instead. Optional (its owner applies or declines it, CR
/// 903.9b: [`owner_decides`]), sourced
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
    let mut zq = def.zq;
    // Engine point (CR 903.9b): the entry hears a move to a library, not to a hand.
    if gx_state::mutant::on("commander-entry-library-only") {
        zq &= !(1 << ZoneClass::LeaveHand as u16 | 1 << ZoneClass::ToHand as u16);
    }
    b.add(&entry_of(&def, src, NIL), zq, Some(si))
}

/// Whether the game can hold a commander (CR 903.3): its format row names
/// a commander rule, or a seat has designated one (`cmd_card`, set by
/// `Designate`). At most eight seat reads, once per rebuild (W5-8).
pub fn game_has(facts: &crate::derive::Facts<'_>) -> bool {
    use core::mem::offset_of;
    use gx_state::store::d13_multiplayer::SeatCmdr;
    const CARD: usize = offset_of!(SeatCmdr, cmd_card_0);
    gx_prog::format::format(facts.format).is_some_and(|f| f.commander.is_some())
        || facts.seats.iter().take(facts.n).any(|s| {
            s.commander
                .get(CARD..CARD + 4)
                .is_some_and(|c| c.iter().any(|&b| b != 0))
        })
}

/// Whether entry `e` is a 903.9b entry, which the commander's owner, not
/// its controller, applies or declines (CR 903.9b; the 616.1 decider still
/// orders the entries). The entry's flags have no free bit (07-repl-entry,
/// 5 bits), so it is known by its rules flag and routine.
pub fn owner_decides(e: &gx_state::store::d07_replacement::ReplEntry) -> bool {
    let def = commander_def();
    e.flags() & flags::RULES != 0 && e.routine == def.routine
}
