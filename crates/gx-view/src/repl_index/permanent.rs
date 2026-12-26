//! The sub-codes of routine form `routine::UMBRA_ARMOR`: its 12-bit argument
//! picks what the entry does to its row (07 "Data"; CR 702.89a, 614.9).

use super::{ReplDef, flags};
pub use gx_prog::repl::permanent::*;
use gx_state::store::d07_replacement::Shield;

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
