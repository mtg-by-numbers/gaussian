//! The entries of definitions that function in every zone (CR 113.6; M1P-8b):
//! "if this would be put into a graveyard from anywhere, ... instead" is
//! listed for its source wherever the source is, not only on the battlefield.
//!
//! A definition marks itself by its affected filter ([`filter::SELF_ANYWHERE`]),
//! so a [`ReplDef`] needs no field of its own. A source outside the battlefield
//! lists only those definitions ([`is`]); on the battlefield [`super::build`]
//! lists all of its definitions as before. A game whose program serves no
//! replacement definitions ([`Program::has_repl_defs`]) pays one flag test per
//! slot a refresh visits; otherwise the cost is one definition lookup per dirty
//! slot outside the battlefield, and no entry beyond a source that carries the
//! filter.

use super::{ReplDef, filter, flags, routine};
use crate::ce::part::Program;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, status};

/// A [`routine::ZONE_REPL`] argument flag for dredge (CR 702.52a): low byte is N.
pub const DREDGE: u16 = 0x100;

/// Whether routine id `id` is a dredge `ZONE_REPL` rewrite (CR 702.52a).
pub const fn is_dredge(id: u16) -> bool {
    routine::form(id) == routine::ZONE_REPL && routine::arg(id) & DREDGE != 0
}

/// The dredge count N carried in a dredge routine id (`DREDGE | N`).
pub const fn dredge_n(id: u16) -> usize {
    (routine::arg(id) & 0xFF) as usize
}

/// Entry flags for `def` (clears `OPTIONAL` under engine point `dredge-mandatory`).
pub(super) fn entry_flags(def: &ReplDef) -> u8 {
    if is_dredge(def.routine) && gx_state::mutant::on("dredge-mandatory") {
        def.flags & !flags::OPTIONAL
    } else {
        def.flags
    }
}

/// Whether `def` functions in every zone (CR 113.6).
pub const fn is(def: &ReplDef) -> bool {
    def.affected == filter::SELF_ANYWHERE
}

/// Whether `def` functions on the battlefield (or an emblem in the command
/// zone): every definition except graveyard-only ones (`GRAVEYARD_OWNER`, CR
/// 702.52a) and graveyard-land dredge grants (`GRANT_GRAVEYARD_LAND`, listed
/// onto the graveyard land cards instead).
pub fn on_battlefield(def: &ReplDef) -> bool {
    (def.affected != filter::GRAVEYARD_OWNER && def.affected != filter::GRANT_GRAVEYARD_LAND)
        || (def.affected == filter::GRAVEYARD_OWNER
            && gx_state::mutant::on("dredge-listed-on-battlefield"))
}

/// Whether `def` functions while its source `slot` is outside the battlefield:
/// `SELF_ANYWHERE` in any zone (CR 113.6), or `GRAVEYARD_OWNER` while in its
/// owner's graveyard (CR 702.52a, 404.1).
pub const fn active_off_bf(def: &ReplDef, slot: &Slot) -> bool {
    def.affected == filter::SELF_ANYWHERE
        || (def.affected == filter::GRAVEYARD_OWNER
            && slot.zone == zone::graveyard(slot.owner() as usize))
}

/// Whether the card in `slot` can have a replacement definition: the program serves
/// some (`served`, [`Program::has_repl_defs`]), or the card is a test stub. A walk
/// reads `served` once.
#[inline]
const fn may_have(served: bool, slot: &Slot) -> bool {
    served || slot.card >= super::stub::FIRST
}

/// The replacement definitions slot `si` has outside the battlefield: its
/// face's, when it is in a zone and neither face down nor stripped of its
/// abilities (CR 708.2a, 613.1f, 702.26b); only those passing [`active_off_bf`]
/// list.
pub(super) fn defs_of<'p>(
    prog: &'p dyn Program,
    copies: bool,
    slot: &Slot,
    ch: &[u8],
    si: usize,
) -> &'p [ReplDef] {
    if !may_have(prog.has_repl_defs(), slot)
        || slot.zone == zone::NONE
        || slot.status & (status::FACE_DOWN | status::PHASED_OUT) != 0
        || crate::chars::flags_at(ch, si) & crate::chars::ch_flag::LOST_ALL != 0
    {
        return &[];
    }
    super::build::slot_defs(prog, copies, slot, ch, si)
}

/// Whether slot `si` outside the battlefield lists an entry of its own; `served` as
/// [`may_have`] reads it.
#[inline]
pub(super) fn lists(
    (prog, served): (&dyn Program, bool),
    copies: bool,
    slot: &Slot,
    ch: &[u8],
    si: usize,
) -> bool {
    may_have(served, slot)
        && defs_of(prog, copies, slot, ch, si)
            .iter()
            .any(|def| active_off_bf(def, slot))
}
