//! `gx-ir::mana`: the typed IR: mana whose spending is restricted (CR 106.1, 106.6, 106.6a).
//!
//! [`ManaMore`] is "add mana, spend it only to cast spells of a kind or to
//! activate abilities of a kind": a fixed production and one [`Only`], whose
//! filters are read by the reader of every other filter. The compile codes the
//! restrictions the engine can test as a unit's class byte (`gx-compile`
//! `routine::mana::class`, `gx-core` `control::admit`) and refuses any other by
//! name, never approximating it.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::effect::Mana;
use crate::filter::Filter;

/// What a restricted unit of mana may pay, or may not (CR 106.6).
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Only {
    /// The spells it may be spent to cast (CR 601.2h); `None` is none.
    pub spells: Option<Filter>,
    /// The sources whose abilities it may be spent to activate (CR 602.2b); `None` is none.
    pub abilities: Option<Sources>,
    /// Other costs it may pay.
    pub purposes: Vec<Purpose>,
    /// A prohibition (CR 118.12): it can't be spent on what the other places name, and pays
    /// anything else, every cost an instruction makes too.
    pub not: bool,
    /// A spell it is spent on can't be countered (CR 101.2, 106.6).
    pub uncounterable: bool,
}

/// The sources of the abilities that mana may be spent to activate (CR 106.6).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Sources {
    /// Which objects.
    pub of: Filter,
    /// Objects in any zone, not only permanents on the battlefield (CR 109.2, 109.2c, 113.7: a
    /// cycling ability is activated from a hand, CR 702.29a).
    pub any_zone: bool,
}

/// A cost that is neither a whole spell's nor any ability's of a source (CR 106.6).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Purpose {
    /// The part of a cost that is {X} (CR 107.3).
    XCost,
    /// A cumulative upkeep cost (CR 702.24a).
    CumulativeUpkeep,
    /// The cost to foretell a card (CR 702.143a).
    Foretell,
    /// A disturb cost (CR 702.146a).
    Disturb,
    /// The cost to gain a level of a Class (CR 717.2a).
    ClassLevel,
    /// The cost to unlock the door of a Room (CR 709.5e).
    UnlockDoor,
    /// The cost to turn permanents of a kind face up (CR 708.7).
    TurnFaceUp(Filter),
    /// An equip ability (CR 702.6a).
    Equip,
    /// A power-up ability (CR 702.193a).
    PowerUp,
    /// A cost that contains {C} (CR 107.4c).
    CostWithColourless,
}

/// A fixed production of mana with a restriction on how it is spent.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ManaMore {
    /// Each type added and how many units of it (CR 106.3).
    pub mana: Vec<(Mana, u8)>,
    /// How it may be spent; `None` is on anything.
    pub only: Option<Only>,
}

// M1P-14 (D-LABEL append)
/// How long a spend rider's grant lasts on the permanent the spell becomes (CR 106.6, 611.2c).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RiderUntil {
    /// Until end of turn (CR 611.2a).
    EndOfTurn,
    /// Indefinitely (for as long as the permanent remains on the battlefield, CR 611.2c).
    Indefinite,
}

/// The spells that a unit of marked mana does something to when it is spent on them (CR 106.6).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SpentOn {
    /// A spell that passes the filter as it is on the stack: its X counted (CR 202.3e), a face-down one as a face-down
    /// one (CR 708.2).
    Passes(Filter),
    /// A creature spell that shares a creature type with a commander its controller owns, in any zone (CR 903.3,
    /// 205.3m, 702.73a; a face-down spell has none, CR 708.2).
    SharesCommanderType,
}

/// What each unit of marked mana does to the spell it is spent on (CR 106.6).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Gives {
    /// The permanent the spell becomes has haste (CR 702.10), however many units.
    Haste(RiderUntil),
    /// It enters with an additional +1/+1 counter for each unit (CR 614.1c).
    Counter,
    /// It enters with an additional +1/+1 counter for each time it was cast from the command zone this game, this
    /// cast included, for each unit (CR 614.1c, 903.8).
    CounterPerCommandCast,
    /// The spell can't be countered (CR 101.2).
    CantBeCountered,
    /// A delayed triggered ability of the spell's controller for each unit, above the spell (CR 603.3, 603.7a).
    Trigger(Box<crate::effect::Body>),
}

/// A mark on mana that may be spent on anything ([`crate::effect::Effect::AddManaMarked`]).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Mark {
    /// The spells it does something to.
    pub spells: SpentOn,
    /// What it does.
    pub gives: Gives,
}
