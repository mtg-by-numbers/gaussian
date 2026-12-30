//! `gx-ir::effect::body`: an ability's announced targets and effects in order
//! ([`Body`]) and a target word spread over optional targets ([`TargetCount`]).
//! Moved unchanged out of `effect.rs` for the 750-line cap (D-CAP-MOVES).

use super::*;

/// An ability's announced targets and its effects in order.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Body {
    /// Targets, one spec per target (CR 601.2c).
    pub targets: Vec<Target>,
    /// Effects, in order (CR 608.2c).
    pub effects: Vec<Effect>,
    // M1T-5
    /// The divided form of the target word that `targets` spreads one spec per
    /// target (CR 601.2d): `Some` only a [`TargetForm::Divided`]; its `total`
    /// is what the controller divides as the spell is put on the stack, and
    /// `Value::Share(i)` reads target `i`'s share. `None` for no division.
    pub divided: Option<TargetForm>,
    // M1S-11
    /// The per-player form of the target word that `targets` spreads one spec
    /// per target (CR 115.1c): `Some` only a [`TargetForm::PerPlayer`]; target
    /// `i` is the one announced for the `i`-th player of its `players`, filtered
    /// `Relation::OpponentSeat(i)`. `None` for no per-player word.
    pub per_player: Option<TargetForm>,
    // #2728
    /// The words of `targets` whose number the announced X sets (CR 601.2c,
    /// 107.3a); empty for constants.
    pub counts: Vec<TargetCount>,
    // #2728
    /// The word of `targets` whose number a triggered ability reads from the
    /// game as it goes on the stack (CR 603.3d, 601.2c); `None` for none.
    pub read: Option<TargetRead>,
    // #4971
    /// A modal spell's modes are chosen by a player other than its controller,
    /// who picks which when there are several (CR 700.2e). `false` for the
    /// controller, as 700.2a says.
    pub modes_by_other: bool,
    // #4923
    /// A triggered ability's text after its effects says it can't be countered
    /// (CR 603.1a, 101.2): it works while the ability is on the stack, so a
    /// counter effect leaves it there. `false` for an ability that can be.
    pub cant_be_countered: bool,
    // #5754
    /// The caps on the sum of one characteristic over a word of `targets`
    /// ("any number of target ... with total mana value 6 or less", CR 601.2c);
    /// the announce step keeps the chosen targets within each. Empty for none.
    pub totals: Vec<TargetTotal>,
    /// The player who chooses some of the targets in place of the controller (CR 601.2c, 603.3d);
    /// `None` when the controller chooses them all.
    pub chooser: Option<TargetChooser>,
    /// Of a reflexive trigger: the objects its text names from the text before it, taken along as its event
    /// group (CR 603.12, 608.2c).
    pub carries: Carries,
}

/// The objects a reflexive trigger takes along as its event group (CR 603.12, 608.2c).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Carries {
    /// None of its own: its text names those of the event of the trigger that puts it, if any.
    #[default]
    Nothing,
    /// Those the instruction it follows moved or made.
    Done,
    /// One object the text before it names, "that creature": a target of the ability that puts it.
    Object(ObjRef),
}

/// Targets a player other than the controller chooses (CR 601.2c, 603.3d). They are still the
/// controller's targets: "you" in their filters is the controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TargetChooser {
    /// Who chooses.
    pub who: Chooser,
    /// Which targets, bit `i` for target `i`.
    pub places: u8,
}

/// Who chooses the targets of a [`TargetChooser`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Chooser {
    /// One player: "target creature of their choice".
    Player(PlayerRef),
    /// An opponent the controller names: "target creature of an opponent's choice".
    AnOpponent,
    /// Nobody: "target creature chosen at random".
    AtRandom,
}

/// A characteristic a [`TargetTotal`] sums or compares (CR 202.3, 208.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TotalProp {
    /// Mana value.
    ManaValue,
    /// Power.
    Power,
    /// Toughness, compared alone.
    Toughness,
    /// Names, compared alone (CR 201.2b).
    Name,
    /// The controller, compared alone (CR 109.4).
    Controller,
}

/// What a [`TargetTotal`] asks: the sum is at most the cap, or the targets compare so.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TotalCap {
    /// A number written on the card.
    Fixed(u16),
    /// The X announced with the spell or ability, or the source's cast X for a
    /// triggered ability (CR 107.3a, 107.3m).
    X,
    /// "With different ...": no two targets are the same in it (CR 201.2b).
    Apart,
    /// "With equal ...": all targets are the same in it.
    Alike,
}

/// "Total `prop` N or less", or "with different" or "equal `prop`", over the `places` targets from `start` (CR 601.2c).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TargetTotal {
    /// The word's first target.
    pub start: u8,
    /// The places it spreads over.
    pub places: u8,
    /// What is summed or compared.
    pub prop: TotalProp,
    /// The most the sum may be, or how they compare.
    pub cap: TotalCap,
}

/// A target word spread over `places` optional targets from `start` of which
/// at most `max` are chosen, `max` read from the game when the ability's
/// targets are chosen (times kicked, an event's amount, a count of objects). With no places in a
/// trigger that chooses modes, `max` is the most modes ("choose up to X", CR 700.2, 603.3c).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TargetRead {
    /// The word's first target.
    pub start: u8,
    /// The places it spreads over.
    pub places: u8,
    /// The most targets: below 0 reads as 0, above `places` as `places`.
    pub max: crate::value::Value,
}

/// A target word spread over `places` optional targets from `start` whose
/// number the announced X bounds: at most X (`max_x`), at least X too (`min_x`).
/// No more than eight targets in all (the engine's limit).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TargetCount {
    /// The word's first target.
    pub start: u8,
    /// The places it spreads over.
    pub places: u8,
    /// "X target ...": fewer than X may not be chosen, nor fewer than the number `Body::read` has.
    pub min_x: bool,
    /// More than X may not be chosen.
    pub max_x: bool,
}
