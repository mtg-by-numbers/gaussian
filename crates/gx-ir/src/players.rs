//! `gx-ir::players`: the typed IR: instructions done for each player in turn (CR 608.2c, 101.4).
//!
//! A [`ForEach`] runs its body once for each seat of a set, in turn order
//! from the active player (CR 101.4); inside the body, [`PlayerRef::Bound`]
//! with the loop's `binding` names the seat the body is at (CR 608.2c). A
//! seat that has left the game is skipped (CR 800.4a).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md#set-registers); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::effect::Effect;

/// Which seats a for-each instruction visits: the sets the engine's
/// `FOR_EACH_SEAT` takes (`gx_prog::filter::seats`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Seats {
    /// Every player still in the game (CR 102.1).
    All,
    /// Every opponent of the ability's controller (CR 102.2, 102.3).
    Opponents,
    /// Every opponent of the ability's controller, starting with the next player in turn order after
    /// that controller (CR 101.4).
    OpponentsFromYou,
    /// Every player still in the game, "starting with you" (CR 701.38a).
    AllFromYou,
    /// As [`Self::AllFromYou`], and each player votes: the body is one vote, done again for each further vote
    /// the player must or may cast (CR 701.38d).
    Voters,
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

/// What a player must be to be a target (CR 115.1, 601.2c, 608.2b): "target player who ...", or for a
/// creature to attack them or block their creatures (CR 508.1c, 509.1b).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Quality {
    /// Another player than this one.
    Not(crate::filter::PlayerRef),
    /// Has more (`Gt`) or fewer (`Lt`) of something than the other player, or by a lead at least
    /// or at most as many.
    Than(Than),
    /// Has at least so many of something.
    AtLeast(crate::flow::Measure, u8),
    /// At least so many of the objects that pass the filter for it share a creature type (CR 205.3m).
    Alike(crate::filter::Filter, u8),
    /// No opponent of the controller has more life (CR 119.1): one with the most life among them.
    MostLife,
    /// They have a poison counter (CR 122.1f).
    Poisoned,
    /// They are the monarch (CR 726.1).
    Monarch,
    /// It is their turn (CR 102.1).
    Active,
    /// They attacked this turn (CR 508.1).
    Attacked,
    /// The ability's source was declared as an attacker attacking them this turn (CR 508.1b, 508.6).
    AttackedBySource,
    /// They attacked this player during their own last turn (CR 508.6, 500.1).
    AttackedInTheirTurn(crate::filter::PlayerRef),
    /// They lost life this turn (CR 119.3).
    LostLife,
    /// The ability's source dealt them damage this turn (CR 120.3a), combat damage only when true
    /// (CR 510.2).
    DamagedBySource(bool),
    /// A possible defending player (CR 506.2, 508.1b): any opponent of the active player still in
    /// the game during the combat phase.
    PossibleDefender,
}

impl Quality {
    /// The filter by which it counts, if it does.
    pub fn counts(&self) -> Option<&crate::filter::Filter> {
        use crate::flow::Measure::Count;
        match self {
            Self::Than(Than { by: Count(f), .. })
            | Self::AtLeast(Count(f), _)
            | Self::Alike(f, _) => Some(f),
            _ => None,
        }
    }
}

/// How many of something a target player has against another player ([`Quality::Than`]).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Than {
    /// What is counted for each of the two.
    pub by: crate::flow::Measure,
    /// How the target player's number compares.
    pub cmp: crate::value::Cmp,
    /// The other player.
    pub other: crate::filter::PlayerRef,
    /// Added to the other player's number: 2 for "at least two more than", -2 for "at least two
    /// fewer than".
    pub lead: i8,
    /// Asked as the target is chosen and not again on resolution ("... than you do as you activate
    /// this ability"; CR 601.2c, 608.2b).
    pub announced: bool,
}

/// An instruction done for each player.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ForEach {
    /// The number the body's [`crate::filter::PlayerRef::Bound`] names this loop's player by.
    pub binding: u8,
    /// The seats it visits, in turn order from the active player (CR 101.4) or from you.
    pub seats: Seats,
    /// The effects done at each seat, in order.
    pub body: Vec<Effect>,
}
