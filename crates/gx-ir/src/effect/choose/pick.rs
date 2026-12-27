//! `gx-ir::effect::pick`: the payload of [`super::Effect::Pick`] (CR 608.2c,
//! 608.2d): objects are picked out of a set, by a player or at random, and the
//! picks are kept for the instructions after it.

use crate::filter::{ObjSet, PlayerRef};
use crate::value::Value;

/// The first id of a set a [`Pick`] keeps. [`ObjSet::Moved`] and its relatives
/// name an earlier effect by its index below this, and a kept set from it on.
pub const KEPT: u8 = 128;

/// Objects picked out of a set and kept.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pick {
    /// Who chooses: one pick list. Of a pick at random, whose instruction it is.
    pub by: PlayerRef,
    /// The objects offered, as the instruction begins.
    pub from: ObjSet,
    /// "A creature card and/or a land card": after the pick out of `from`, one more pick of the
    /// same number out of each of these, among the objects not picked yet (CR 608.2d). All the
    /// picks are kept as one set.
    pub also: Vec<ObjSet>,
    /// How many: as many of them as there are (CR 609.3). `None`: any number.
    pub n: Option<Value>,
    /// Fewer than `n` may be picked, none included.
    pub up_to: bool,
    /// Nobody chooses: each pick is random among those left.
    pub at_random: bool,
    /// The id, from [`KEPT`], the picks are read by: `ObjSet::Moved(keep)`.
    pub keep: u8,
    /// The id the objects offered and not picked are read by.
    pub rest: Option<u8>,
}
