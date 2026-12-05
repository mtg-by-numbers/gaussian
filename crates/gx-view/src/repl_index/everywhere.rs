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

use super::{ReplDef, filter};
use crate::ce::part::Program;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, status};

/// Whether `def` functions in every zone (CR 113.6).
pub const fn is(def: &ReplDef) -> bool {
    def.affected == filter::SELF_ANYWHERE
}

/// The replacement definitions slot `si` has outside the battlefield: its
/// face's, when it is in a zone and neither face down nor stripped of its
/// abilities (CR 708.2a, 613.1f, 702.26b); only the ones that are [`is`] list.
pub(super) fn defs_of<'p>(
    prog: &'p dyn Program,
    copies: bool,
    slot: &Slot,
    ch: &[u8],
    si: usize,
) -> &'p [ReplDef] {
    if !prog.has_repl_defs()
        || slot.zone == zone::NONE
        || slot.status & (status::FACE_DOWN | status::PHASED_OUT) != 0
        || crate::chars::flags_at(ch, si) & crate::chars::ch_flag::LOST_ALL != 0
    {
        return &[];
    }
    super::build::slot_defs(prog, copies, slot, ch, si)
}

/// Whether slot `si` outside the battlefield lists an entry of its own.
pub(super) fn lists(prog: &dyn Program, copies: bool, slot: &Slot, ch: &[u8], si: usize) -> bool {
    defs_of(prog, copies, slot, ch, si).iter().any(is)
}
