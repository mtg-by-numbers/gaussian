//! `gx-ir::effect::choose_each`: the payload of [`super::Effect::ChooseEach`]
//! (CR 608.2d, 101.4, 800.4a): for each player of a set, one permanent of that
//! player's is chosen, and every pick is then acted on together.

use super::ChooseActKind;
use crate::filter::ObjSet;

/// Whose seats the loop visits, in turn order from the active player.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EachSeats {
    /// Every player still in the game.
    All,
    /// Every opponent of the ability's controller.
    Opponents,
}

/// Who makes the choice at each seat.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EachChooser {
    /// The loop's own player chooses among the permanents they control:
    /// "each opponent chooses a creature they control".
    Seat,
    /// The ability's controller chooses among the loop's player's permanents:
    /// "for each opponent, choose a creature that player controls". Only with
    /// [`EachSeats::Opponents`].
    Controller,
}

/// The choice [`super::Effect::ChooseEach`] poses and what it does.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChooseEach {
    /// The seats the loop visits.
    pub seats: EachSeats,
    /// Who chooses at each seat.
    pub chooser: EachChooser,
    /// The number the set's `Relation::Bound` names the loop's player by.
    pub binding: u8,
    /// A battlefield `Zone` set read once for each player; the permanents the
    /// player controls are the choice's candidates, a control conjunct of the
    /// loop's player is not part of the set.
    pub set: ObjSet,
    /// What happens to the picks, once every player has chosen.
    pub act: ChooseActKind,
}
