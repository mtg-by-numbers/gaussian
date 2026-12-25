//! The sub-codes of routine form [`routine::UMBRA_ARMOR`]: its 12-bit argument
//! picks what the entry does to its row (07 "Data"; CR 702.89a, 614.9).

use super::{ReplDef, flags, routine};
use gx_state::store::d07_replacement::Shield;

/// Umbra armor (CR 702.89a), the argument the form has always carried.
pub const UMBRA: u16 = 0;
/// Damage that would be dealt to the affected recipient is dealt to the
/// entry's source permanent instead (CR 614.9).
pub const DAMAGE_TO_SOURCE: u16 = 1;
/// The same, dealt to the entry's controller (CR 614.9).
pub const DAMAGE_TO_CONTROLLER: u16 = 2;
/// The same, dealt to the permanent the entry's source is attached to (CR 614.9).
pub const DAMAGE_TO_HOST: u16 = 3;
/// The same, dealt to the controller of the damage source (CR 614.9, 113.7a).
pub const DAMAGE_TO_DEALER: u16 = 4;
/// The argument of a `SHIELD_GAIN` whose controller exiles as many cards from the
/// top of their library as damage was prevented, in place of the life (CR 615.5).
pub const EXILE_TOP: u16 = 1;

/// The routine id of a damage redirect with sub-code `sub`.
pub const fn damage_to(sub: u16) -> u16 {
    routine::code(routine::UMBRA_ARMOR, sub)
}

/// Whether routine id `id` is a damage redirect (form 15, sub-code 1 to 4).
pub const fn is_damage_to(id: u16) -> bool {
    routine::form(id) == routine::UMBRA_ARMOR
        && matches!(routine::arg(id), DAMAGE_TO_SOURCE..=DAMAGE_TO_DEALER)
}

/// The entry of a plain shield row whose `rider` is a damage redirect (CR 614.9):
/// the shield's keys and recipient, not a prevention (CR 615 does not apply to it).
pub(super) fn shield_redirect(sh: &Shield) -> ReplDef {
    ReplDef {
        flags: flags::RULES,
        routine: sh.rider,
        ..super::shield_def(sh.source_filter)
    }
}

/// The entry of a plain shield row whose `rider` is a `SHIELD_GAIN`: the prevention
/// of the row, which its life or its exiled cards follow (CR 615.5).
pub(super) fn shield_then(sh: &Shield) -> ReplDef {
    ReplDef {
        routine: sh.rider,
        ..super::shield_def(sh.source_filter)
    }
}
