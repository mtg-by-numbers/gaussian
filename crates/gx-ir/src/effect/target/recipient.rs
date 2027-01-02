//! `gx-ir::effect::target::recipient`: [`Recipient`], moved out of [`super`] (the file-length cap).

use super::super::{ObjRef, ObjSet, PlayerRef, PlayerSet};

/// What damage is dealt to (CR 120.1).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Recipient {
    /// The ability's target `i`: an object or a player.
    Target(u8),
    /// Each object of a set.
    Objects(ObjSet),
    /// Each object of a set as it stands whenever the effect is read: a
    /// rules-only continuous effect over a live set ("creatures your
    /// opponents control attack this turn if able"), which CR 611.2c does
    /// not lock. Only [`Continuous`](crate::continuous::Continuous) uses it.
    Live(ObjSet),
    /// Each player of a set.
    Players(PlayerSet),
    // M1Z-10 (seam M1Z-3)
    /// The player or planeswalker (or battle) the object is attacking
    /// (CR 120.3, 506.3).
    AttackedBy(ObjRef),
    /// The player or a planeswalker that player controls, chosen on resolution
    /// (CR 608.2d).
    PlayerOrPlaneswalker(PlayerRef),
}
