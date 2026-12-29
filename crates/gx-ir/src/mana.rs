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
use crate::keyword::Keyword;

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

/// Mana that may be spent on anything, and gives the spell it is spent on a
/// keyword when that spell passes the rider's filter (CR 106.6).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ManaRider {
    /// Fixed mana types added and how many units of each (CR 106.3); the compile refuses `Any`/`Chosen`.
    pub mana: Vec<(Mana, u8)>,
    /// The spells the rider applies to.
    pub spells: Filter,
    /// What the spell gains (CR 702); the compile builds `Keyword::Haste` only.
    pub keyword: Keyword,
    /// How long the granted keyword lasts on the permanent the spell becomes (CR 106.6, 611.2c).
    pub until: RiderUntil,
}

// #4577 mana that does something when it is spent (D-LABEL append)
/// The spells a mana rider's trigger is made for (CR 106.6, 603.7a), a closed
/// set; any other filter is refused at lowering, never approximated.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SpentOn {
    /// A creature spell of this subtype (CR 205.3; a face-down spell has none, CR 708.2).
    CreatureSubtype(String),
    /// A creature spell that shares a creature type with a commander its
    /// controller owns, in any zone (CR 903.3, 205.3m, 702.73a; a face-down
    /// spell has none, CR 708.2). The compile refuses it by name until the
    /// engine reads it.
    SharesCommanderType,
    /// A spell of this mana value or more, of any kind, as it is on the stack
    /// with its X counted (CR 106.6, 202.3e; a face-down spell has value 0, CR 708.2).
    ManaValueAtLeast(u8),
}

/// Mana that may be spent on anything and, when a unit of it is spent on a
/// spell of a kind, makes a delayed triggered ability its controller controls,
/// once for each such unit (CR 106.6, 603.7a); it goes on the stack above the
/// spell (CR 603.3).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ManaWhenSpent {
    /// Fixed mana types added and how many units of each (CR 106.3).
    pub mana: Vec<(Mana, u8)>,
    /// The spells whose casting it triggers on.
    pub spells: SpentOn,
    /// What the trigger does: effects that read only its controller (refused otherwise at lowering).
    pub body: crate::effect::Body,
    /// The mana is one of the colours in its controller's commander's colour
    /// identity (CR 106.1, 903.4f): `mana` is `[(Mana::Any, 1)]`, which the
    /// compile splits into one ability per colour of the identity.
    pub identity: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ManaRider` and `RiderUntil` round-trip `Clone` and `Eq`.
    #[test]
    fn mana_rider_round_trips_clone_and_eq() {
        let r = ManaRider {
            mana: vec![(Mana::R, 1)],
            spells: Filter::Type(crate::filter::CardType::Creature),
            keyword: Keyword::Haste,
            until: RiderUntil::EndOfTurn,
        };
        assert_eq!(r.clone(), r);
        let mut other = r.clone();
        other.until = RiderUntil::Indefinite;
        assert_ne!(other, r);
    }
}
