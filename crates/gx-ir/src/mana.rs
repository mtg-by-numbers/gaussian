//! `gx-ir::mana`: the typed IR: mana whose spending is restricted (CR 106.1, 106.6, 106.6a).
//!
//! [`ManaMore`] is "add mana, spend it only to cast spells of a kind or to
//! activate abilities of a kind": a fixed production and, per use, the
//! kind it may pay (`Use`). The restriction is a small closed set (the
//! cases the corpus prints most, by card type), so a program needs no table
//! of restrictions: the unit's restriction class is the pair of uses coded
//! in six bits ([`ManaMore::class`]), and the engine decodes the class the
//! same way (`gx-core` `control::admit`). A lone spell subtype ("only to
//! cast an Angel spell") is [`ManaMore::spell_subtype`]: the compile gives
//! it class `64 + k`, its place in the program's subtype list, the class
//! byte holding 0 to 255. A restriction outside the set is refused by name
//! at lowering, never approximated.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::effect::Mana;
use crate::keyword::Keyword;

/// What a restricted unit of mana may pay (CR 106.6): which spells it may
/// cast, or which abilities it may activate, by their card types.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Use {
    /// Nothing of this kind.
    None,
    /// Any.
    Any,
    /// Creature spells, or abilities of creatures.
    Creature,
    /// Artifact spells, or abilities of artifacts.
    Artifact,
    /// Planeswalker spells, or abilities of planeswalkers.
    Planeswalker,
    /// Instant and sorcery spells (never an ability's source: a permanent).
    InstantOrSorcery,
    /// Spells that are not creature spells, or abilities of non-creatures.
    NonCreature,
    /// Land spells (never cast) or abilities of lands.
    Land,
}

impl Use {
    /// The three-bit code of the use: its place in the unit's class.
    pub const fn code(self) -> u8 {
        match self {
            Use::None => 0,
            Use::Any => 1,
            Use::Creature => 2,
            Use::Artifact => 3,
            Use::Planeswalker => 4,
            Use::InstantOrSorcery => 5,
            Use::NonCreature => 6,
            Use::Land => 7,
        }
    }
}

/// A fixed production of mana with a restriction on how it is spent.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ManaMore {
    /// Each type added and how many units of it (CR 106.3).
    pub mana: Vec<(Mana, u8)>,
    /// The spells it may pay for (CR 601.2g, 601.2h).
    pub spell: Use,
    /// The abilities it may pay for (CR 602.2b).
    pub ability: Use,
    /// The one creature subtype whose spells it may pay for (CR 205.3,
    /// 106.6): "spend this mana only to cast an Angel spell". A unit it
    /// restricts is any spell of that subtype, `spell` being [`Use::Any`];
    /// with `spell` [`Use::Creature`] (IR 105) it is a creature spell of that
    /// subtype, both conditions ("a Dragon creature spell": a Kindred Dragon
    /// spell is not a creature spell, CR 106.6, 205.3).
    /// Its class is not the coded pair: the compile numbers the subtype
    /// `64 + k` in the program's `Program::mana_subtypes` list, as
    /// `gx-compile` `routine::mana` writes it.
    pub spell_subtype: Option<String>,
    /// The one subtype whose sources' abilities it may also pay for (CR 205.3,
    /// 106.6): "spend this mana only to cast an Angel spell or activate an
    /// ability of an Angel". Set only with `spell_subtype` naming the same
    /// subtype (two different ones are refused at lowering) and `ability`
    /// [`Use::None`]. The compile marks the subtype's entry in the program's
    /// `Program::mana_subtypes` list (`gx_prog::spell::MANA_SUB_ABILITY`), so
    /// the class is still `64 + k`.
    pub ability_subtype: Option<String>,
    /// The abilities it may pay for (`ability`, or `ability_subtype`'s sources)
    /// are those of sources in any zone, not only permanents on the battlefield
    /// (CR 109.2c, 113.7, 602.2b: a cycling ability is activated from a hand,
    /// CR 702.29a). False, the default, is the battlefield only. Meaningful
    /// only with a card-type or subtype ability use; the compile refuses it
    /// beside `Use::None` or `Use::Any` (which already admit every zone).
    /// Appended at IR 3538 (D-LABEL append).
    pub ability_any_zone: bool,
    /// The restriction is a prohibition (CR 106.6, 118.12): the mana may not
    /// be spent to cast a spell that `spell` does not admit, and pays anything
    /// else, every ability and every cost an instruction makes. `spell` is the
    /// one use it still pays ("can't cast a nonartifact spell" is
    /// [`Use::Artifact`]); `ability` is [`Use::Any`], and no subtype or zone
    /// flag is set (the compile refuses `compile:mana prohibition` otherwise).
    /// False, the default, is a spending restriction ("only"). Appended at
    /// IR 2366 (D-LABEL append).
    pub prohibition: bool,
    /// The mana pays only creature spells of the creature type its source chose
    /// as it entered (CR 607.2d, 106.6, 205.3m), and with
    /// [`ChosenUse::SpellOrAbility`] abilities of creatures of that type too.
    /// With it `spell` is [`Use::Creature`] and `ability` is [`Use::None`], or
    /// [`Use::Creature`] for the second; no subtype, zone or prohibition flag
    /// is set (the compile refuses `compile:mana chosen type` otherwise). None,
    /// the default, is no such limit. Appended at IR 2366 (D-LABEL append).
    pub of_chosen: Option<ChosenUse>,
    /// The mana pays only a spell with this property as it is on the stack while it is paid
    /// for (CR 106.6, 601.2g): "spend this mana only to cast a colorless spell". With it
    /// `spell` is [`Use::Any`], `ability` [`Use::None`] and no other flag is set (else
    /// `compile:mana spell property`). `Use` has no code left, so it is a place of its own in
    /// the restricted list (`MANA_SUB_PROP`). None is no such limit. Appended at IR 2366.
    pub spell_prop: Option<SpellProp>,
}

/// A property of the spell itself that mana may be limited to (CR 106.6, 105.2, 702.114).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SpellProp {
    /// A colorless spell (CR 105.2c).
    Colourless,
    /// A multicolored spell (CR 105.2b).
    Multicoloured,
    /// A spell with devoid (CR 702.114a), which is colorless.
    Devoid,
}

impl SpellProp {
    /// Its code in a list entry (1 to 3).
    pub const fn code(self) -> u8 {
        match self {
            SpellProp::Colourless => 1,
            SpellProp::Multicoloured => 2,
            SpellProp::Devoid => 3,
        }
    }
}

/// What mana limited to the creature type its source chose may pay (CR 106.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChosenUse {
    /// Creature spells of the chosen type.
    Spell,
    /// Creature spells of the chosen type, and abilities of creatures of it.
    SpellOrAbility,
}

impl ManaMore {
    /// The restriction class its units carry, 1 to 63 (the unit key's class
    /// byte, `gx_state::event::mana::key`): the spell use in bits 3 to 5,
    /// the ability use in bits 0 to 2. 0, unrestricted, is never made: a
    /// restriction that allows nothing is refused at lowering. A subtype
    /// restriction (`spell_subtype`) has no class here: the compile gives
    /// it `64 + k`, its place in the program's subtype list.
    pub const fn class(&self) -> u8 {
        self.spell.code() << 3 | self.ability.code()
    }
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
    /// The spells the rider applies to (`Use::Creature` on every printed card).
    pub spell: Use,
    /// And of this subtype, when set (a creature spell of it, CR 205.3).
    pub spell_subtype: Option<String>,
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

    /// The class of each pair is the coded pair, never 0 for a real one.
    #[test]
    fn class_is_the_coded_pair() {
        let m = |spell, ability| ManaMore {
            mana: vec![(Mana::C, 2)],
            spell,
            ability,
            spell_subtype: None,
            ability_subtype: None,
            ability_any_zone: false,
            prohibition: false,
            of_chosen: None,
            spell_prop: None,
        };
        assert_eq!(m(Use::Creature, Use::None).class(), 0b010_000);
        assert_eq!(m(Use::Artifact, Use::Artifact).class(), 0b011_011);
        assert_eq!(m(Use::None, Use::Any).class(), 0b000_001);
        assert_eq!(m(Use::Land, Use::Land).class(), 63);
    }

    /// `ManaRider` and `RiderUntil` round-trip `Clone` and `Eq`.
    #[test]
    fn mana_rider_round_trips_clone_and_eq() {
        let r = ManaRider {
            mana: vec![(Mana::R, 1)],
            spell: Use::Creature,
            spell_subtype: None,
            keyword: Keyword::Haste,
            until: RiderUntil::EndOfTurn,
        };
        assert_eq!(r.clone(), r);
        let mut other = r.clone();
        other.until = RiderUntil::Indefinite;
        assert_ne!(other, r);
    }
}
