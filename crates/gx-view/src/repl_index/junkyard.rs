//! The CR 718.6 rules entries of `repl_index` (07 "Data"): one mandatory redirect for each card with the Attraction
//! back on the battlefield or in exile. A move to a hand, a library, a graveyard or the stack puts it into its
//! owner's junkyard, a pile in the command zone, instead.
//!
//! Cost: one bit of the rebuild's rules word; a game without Attractions tests nothing for a slot.

use super::{Build, NIL, ReplDef, class, entry_of, filter, flags, qual, routine};
use crate::attraction;
use crate::ce::part::Program;
use crate::derive::DeriveError;
use gx_state::event::EventKind;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, ZoneClass};

/// The zone-move classes of CR 718.6: to any zone but the battlefield, exile and the command zone.
pub const ZQ: u16 = 1 << ZoneClass::Die as u16
    | 1 << ZoneClass::LeaveHand as u16
    | 1 << ZoneClass::LeaveLibrary as u16
    | 1 << ZoneClass::ToGraveyard as u16
    | 1 << ZoneClass::ToHand as u16
    | 1 << ZoneClass::ToLibrary as u16
    | 1 << ZoneClass::ToStack as u16;

/// The entry of one such card. It is ordered with every other replacement of the move (CR 616.1).
pub const fn def() -> ReplDef {
    ReplDef {
        kind: EventKind::ZoneMove,
        zq: ZQ,
        qualifier: qual::ANY,
        class: class::OTHER,
        flags: flags::RULES,
        routine: routine::code(routine::REDIRECT, routine::ZONE_JUNKYARD),
        affected: filter::SELF,
        source: filter::ANY,
    }
}

/// Whether `slot` has the entry in a game with Attractions, which the caller tests ([`attraction::any`]): only opening an Attraction moves a card out of an
/// Attraction deck, and nothing takes one out of a junkyard, so a card there has none.
pub fn here(prog: &dyn Program, slot: &Slot, n: usize) -> bool {
    (slot.zone == zone::battlefield(n) || slot.zone == zone::exile(n))
        && !gx_state::mutant::on("attraction-goes-to-the-graveyard")
        && attraction::has_back(prog, slot)
}

/// Adds the entry of the card in slot `si`.
pub(super) fn add(b: &mut Build<'_>, slot: &Slot, si: usize) -> Result<(), DeriveError> {
    let src = ObjRef {
        slot: si as u16,
        incarnation: slot.incarnation,
    }
    .to_u32();
    let def = def();
    b.add(&entry_of(&def, src, NIL), def.zq, Some(si))
}
