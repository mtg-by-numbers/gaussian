//! `gx-ir::cda`: the typed IR: type, colour, size and ability changes that
//! characteristic-defining abilities and resolved effects make (CR 604.3,
//! 613.1d, 613.1e, 613.1f, 613.4a, 613.4b).
//!
//! A [`Cda`] is one [`CdaChange`] and whether it is a characteristic-defining
//! ability (CR 604.3: it works in every zone and sets size in layer 7a, CR
//! 613.4a, not 7b). Sizes are constants except [`CdaChange::SetBasePtCount`],
//! the counted size of a characteristic-defining ability (CR 604.3a), which
//! carries the [`crate::value::Value`] the count is read from.
//!
//! [`Cda`] holds lists, so [`crate::statics::key`] orders it by [`Cda::code`].
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md), [06-layers.md](../../../docs/hld/06-layers.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{CardType, Colour, Supertype};

/// Whether a change sets or adds (CR 613.1d, 613.1e).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Mode {
    /// The characteristic becomes exactly these.
    Set,
    /// These are added to it.
    Add,
}

/// Which creature types a change names (CR 205.3m).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Types {
    /// Exactly these, by name (an empty list names none).
    Listed(Vec<String>),
    /// Every creature type (CR 702.73a).
    All,
}

/// What one change does to an object.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CdaChange {
    /// Layer 4: these card types are added (CR 613.1d).
    AddTypes(Vec<CardType>),
    /// Layer 4: the card types become these (CR 613.1d).
    SetTypes(Vec<CardType>),
    /// Layer 4: creature types set or added (CR 613.1d, 205.3m).
    CreatureTypes {
        /// Set or add.
        mode: Mode,
        /// Which.
        set: Types,
    },
    /// Layer 5: colours set or added; an empty set makes it colourless (CR 613.1e).
    Colors {
        /// Set or add.
        mode: Mode,
        /// Which.
        colours: Vec<Colour>,
    },
    /// Base power and toughness become these (layer 7b, or 7a for a CDA; CR 613.4a, 613.4b).
    SetBasePt(i16, i16),
    /// Base power becomes this.
    SetPower(i16),
    /// Base toughness becomes this.
    SetToughness(i16),
    /// Layer 6: loses all abilities (CR 613.1f).
    LoseAllAbilities,
    /// CR 604.3, 613.4a: base power and toughness each become this count
    /// (layer 7a; a characteristic-defining ability).
    SetBasePtCount(crate::value::Value),
    /// Layer 4: the creature type its source's controller chose as it
    /// entered is added to the source (CR 607.2, 613.1d, 205.3m); nothing is
    /// added when none was chosen.
    AddChosenType,
    /// CR 604.3, 208.2a, 613.4a: base power becomes this count and base
    /// toughness keeps its printed number (layer 7a; a characteristic-defining
    /// ability of a `*/N` card).
    SetPowerCount(crate::value::Value),
    /// Layer 4: land subtypes set or added (CR 205.3i, 305.7, 613.1d).
    LandTypes {
        /// Set or add.
        mode: Mode,
        /// Which, by name.
        types: Vec<String>,
    },
    // SIGN: #5159 list 096 PR a, appended
    /// Layer 4: these supertypes are added (CR 205.4, 613.1d).
    AddSupertypes(Vec<Supertype>),
    // SIGN: #4988 deck-reasons-h, appended
    /// CR 604.3, 208.2a, 613.4a: base toughness gains this count over its
    /// printed fixed part, power keeping its own (layer 7a; a
    /// characteristic-defining ability of an `N/*` card).
    SetToughnessCount(crate::value::Value),
    /// Layer 4: the creature types become the one the ability's controller
    /// chose as it resolved ("becomes the creature type of your choice", CR
    /// 205.3m, 608.2d, 613.1d); a resolved effect's change only.
    SetChosenType,
    /// Layer 5: the colour its source's controller chose as it entered is set
    /// or added ("is the chosen color", CR 105.3, 607.2d, 613.1e); nothing
    /// changes when none was chosen.
    ChosenColor(Mode),
    // SIGN: #7310, appended
    /// Layer 4: these card types are removed ("isn't a creature", CR 205.1a, 613.1d).
    RemoveTypes(Vec<CardType>),
    /// Layer 4: these supertypes are removed ("isn't legendary", CR 205.4b, 613.1d).
    RemoveSupertypes(Vec<Supertype>),
    /// Layer 4: subtypes that are neither creature nor land types (artifact or
    /// enchantment types, CR 205.3g, 205.3h) added to the old ones, or put in the
    /// place of those of the same set (CR 205.1a, 205.1b, 613.1d).
    OtherTypes {
        /// Set or add.
        mode: Mode,
        /// Which, by name.
        types: Vec<String>,
    },
    /// Layer 4: these subtypes are removed, by name (CR 205.1a, 613.1d).
    RemoveSubtypes(Vec<String>),
    /// Layer 7d: power and toughness are switched (CR 613.4d).
    SwitchPt,
}

/// One change of a characteristic-defining ability or a resolved effect.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Cda {
    /// What it does.
    pub change: CdaChange,
    /// A characteristic-defining ability (CR 604.3): works in every zone.
    pub cda: bool,
}

impl Cda {
    /// A total-order key as two numbers: an FNV-1a hash of the whole value.
    /// `statics::key` has room for two numbers only, and this value holds
    /// lists; two different values collide with chance 2^-64.
    pub fn code(&self) -> (i32, i32) {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut eat = |b: u8| h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        let num = |n: i16, eat: &mut dyn FnMut(u8)| n.to_le_bytes().into_iter().for_each(eat);
        let mode = |m: Mode| u8::from(m == Mode::Add);
        eat(u8::from(self.cda));
        match &self.change {
            CdaChange::AddTypes(v) | CdaChange::SetTypes(v) => {
                eat(if matches!(self.change, CdaChange::AddTypes(_)) {
                    1
                } else {
                    2
                });
                v.iter().for_each(|t| eat(*t as u8));
            }
            CdaChange::CreatureTypes { mode: m, set } => {
                eat(3);
                eat(mode(*m));
                match set {
                    Types::All => eat(0),
                    Types::Listed(v) => {
                        eat(1);
                        for s in v {
                            s.bytes().for_each(&mut eat);
                            eat(0);
                        }
                    }
                }
            }
            CdaChange::Colors { mode: m, colours } => {
                eat(4);
                eat(mode(*m));
                colours.iter().for_each(|c| eat(*c as u8));
            }
            CdaChange::SetBasePt(p, t) => {
                eat(5);
                num(*p, &mut eat);
                num(*t, &mut eat);
            }
            CdaChange::SetPower(p) => {
                eat(6);
                num(*p, &mut eat);
            }
            CdaChange::SetToughness(t) => {
                eat(7);
                num(*t, &mut eat);
            }
            CdaChange::LoseAllAbilities => eat(8),
            CdaChange::SetBasePtCount(v) => {
                eat(9);
                let mut sink = Bytes(&mut eat);
                core::hash::Hash::hash(v, &mut sink);
            }
            CdaChange::AddChosenType => eat(10),
            CdaChange::SetPowerCount(v) => {
                eat(11);
                let mut sink = Bytes(&mut eat);
                core::hash::Hash::hash(v, &mut sink);
            }
            CdaChange::LandTypes { mode: m, types } => {
                eat(12);
                eat(mode(*m));
                for s in types {
                    s.bytes().for_each(&mut eat);
                    eat(0);
                }
            }
            CdaChange::AddSupertypes(v) => {
                eat(13);
                v.iter().for_each(|s| eat(*s as u8));
            }
            CdaChange::SetToughnessCount(v) => {
                eat(14);
                let mut sink = Bytes(&mut eat);
                core::hash::Hash::hash(v, &mut sink);
            }
            CdaChange::SetChosenType => eat(15),
            CdaChange::ChosenColor(m) => [16, mode(*m)].into_iter().for_each(&mut eat),
            CdaChange::RemoveTypes(v) => {
                eat(17);
                v.iter().for_each(|t| eat(*t as u8));
            }
            CdaChange::RemoveSupertypes(v) => {
                eat(18);
                v.iter().for_each(|s| eat(*s as u8));
            }
            CdaChange::OtherTypes { mode: m, types } => {
                eat(19);
                eat(mode(*m));
                for s in types {
                    s.bytes().for_each(&mut eat);
                    eat(0);
                }
            }
            CdaChange::RemoveSubtypes(types) => {
                eat(20);
                for s in types {
                    s.bytes().for_each(&mut eat);
                    eat(0);
                }
            }
            CdaChange::SwitchPt => eat(21),
        }
        ((h >> 32) as i32, h as i32)
    }
}

/// A [`core::hash::Hasher`] feeding its bytes to [`Cda::code`]'s fold, so a
/// [`crate::value::Value`] (which holds lists) is hashed by its derived
/// `Hash`, consistent with its equality.
struct Bytes<'a>(&'a mut dyn FnMut(u8));

impl core::hash::Hasher for Bytes<'_> {
    fn finish(&self) -> u64 {
        0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            (self.0)(b);
        }
    }
}
