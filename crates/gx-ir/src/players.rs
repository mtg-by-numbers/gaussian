//! `gx-ir::players`: the typed IR: instructions done for each player in turn (CR 608.2c, 101.4).
//!
//! A [`ForEach`] runs its body once for each seat of a set, in turn order
//! from the active player (CR 101.4); inside the body, [`PlayerRef::Bound`]
//! with the loop's `binding` names the seat the body is at (CR 608.2c). A
//! seat that has left the game is skipped (CR 800.4a).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md#set-registers); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::effect::Effect;

/// Which seats a for-each instruction visits: the two sets the engine's
/// `FOR_EACH_SEAT` takes (`gx_prog::filter::seats`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Seats {
    /// Every player still in the game (CR 102.1).
    All,
    /// Every opponent of the ability's controller (CR 102.2, 102.3).
    Opponents,
}

/// The players of some seats of whom a condition is true (CR 102.1, 603.4, 608.2h): "an
/// opponent has 10 or less life", "for each opponent who was dealt damage this turn".
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Who {
    /// The players asked about.
    pub seats: Seats,
    /// The number the condition's [`crate::filter::PlayerRef::Bound`] names that player by.
    pub binding: u8,
    /// What is true of the player.
    pub cond: crate::flow::Cond,
}

/// An instruction done for each player.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ForEach {
    /// The number the body's [`crate::filter::PlayerRef::Bound`] names this loop's player by.
    pub binding: u8,
    /// The seats it visits, in turn order from the active player (CR 101.4).
    pub seats: Seats,
    /// The effects done at each seat, in order.
    pub body: Vec<Effect>,
}
