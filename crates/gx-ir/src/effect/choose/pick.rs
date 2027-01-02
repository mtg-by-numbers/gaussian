//! `gx-ir::effect::pick`: the payload of [`super::Effect::Pick`] (CR 608.2c,
//! 608.2d): objects are picked out of a set, by a player or at random, and the
//! picks are kept for the instructions after it.

use crate::filter::{ObjSet, PlayerRef, Prop};
use crate::players::Seats;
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
    /// Whether one object may stand for several of the kinds `from` and `also` (CR 608.2d).
    pub share: Share,
    /// What `rest` is out of, when that is more than the objects of the kinds offered: "the rest" of the
    /// lands of which one of each basic land type was chosen (CR 608.2c).
    pub whole: Option<ObjSet>,
    /// How many: as many of them as there are (CR 609.3). `None`: any number.
    pub n: Option<Value>,
    /// Fewer than `n` may be picked, none included.
    pub up_to: bool,
    /// Nobody chooses: each pick is random among those left.
    pub at_random: bool,
    /// What the picks must have in common or add up to.
    pub rule: Option<PickRule>,
    /// The id, from [`KEPT`], the picks are read by: `ObjSet::Moved(keep)`.
    pub keep: u8,
    /// The id the objects offered and not picked are read by.
    pub rest: Option<u8>,
    /// "Each player chooses": the whole pick is made once for each of these seats in turn, before
    /// anything is done with a pick, and all the picks are one set (CR 101.4, 608.2d). The number is
    /// the [`PlayerRef::Bound`] that names the seat in `by` and `from`.
    pub each: Option<(Seats, u8)>,
    /// The picks are one of two piles the offered objects are separated into, and `rest` the other
    /// (CR 700.3): either may be empty. A [`ChoosePile`] right after it says which is chosen.
    pub pile: bool,
    /// Each pick of `each` is a vote: the picks kept are the objects with the most votes, every one of them in
    /// a tie (CR 701.38a).
    pub votes: bool,
}

/// How the kinds of a [`Pick`] share the objects offered (CR 608.2d).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Share {
    /// Each object stands for one kind.
    #[default]
    Apart,
    /// An object may be chosen again for each kind that it is of: "a land of each basic land type".
    Again,
    /// Each object stands for one of the two kinds, and each pick leaves one for the other where it can:
    /// "sacrifices an artifact and a land" gives up two permanents if that is possible (CR 609.3).
    Most,
}

/// One of the two piles a [`Pick`] made is chosen (CR 700.3): from then on `chosen` names its
/// objects and `other` those of the other pile. A pile is no object (700.3b), and nothing has
/// moved (700.3c).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChoosePile {
    /// Who chooses.
    pub by: PlayerRef,
    /// The id of the picks, and of the chosen pile afterwards.
    pub chosen: u8,
    /// The id of what was not picked, and of the pile not chosen afterwards.
    pub other: u8,
    /// Piles each player made of their own objects: one is chosen for each of these seats, whose
    /// objects are this set, with the number the seat is bound to in it.
    pub each: Option<(Seats, u8, ObjSet)>,
}

/// What the objects of one [`Pick`] must have in common or add up to (CR 608.2d).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PickRule {
    /// "With different powers": no two have the same number.
    Different(Prop),
    /// "With different names" (CR 201.2b).
    DifferentNames,
    /// "For each card type, a card of that type": each pick stands for a card type of its own, so an
    /// object of two types may stand for either (CR 205.2a, 608.2d).
    OneOfEachCardType,
    /// The same for the permanent types alone: an instant or a sorcery stands for none (CR 110.4).
    OneOfEachPermanentType,
    /// "With total mana value 4 or less": the sum over all of them.
    TotalAtMost(Prop, Value),
    /// Each pick is a different object from those picked before it (CR 608.2d, 101.4).
    Unpicked,
}
