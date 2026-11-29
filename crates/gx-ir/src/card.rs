//! `gx-ir::card`: the typed IR: a face's characteristics and abilities
//! (CR 109.3, 200 to 213).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::ability::Ability;
use crate::cost::ManaCost;
use crate::filter::{CardType, Supertype};

/// One lowered face.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Card {
    /// Card types (CR 205.2).
    pub types: Vec<CardType>,
    /// Supertypes (CR 205.4).
    pub supertypes: Vec<Supertype>,
    /// Subtype names (CR 205.3): vocabulary, kept for filters.
    pub subtypes: Vec<String>,
    /// The mana cost, None for a card with none (CR 202.1b).
    pub cost: Option<ManaCost>,
    /// Printed power and toughness (CR 208.1).
    pub pt: Option<(i16, i16)>,
    /// Abilities in printed order, intrinsic mana abilities (CR 305.6)
    /// after them.
    pub abilities: Vec<Ability>,
}

impl Card {
    /// Whether it has the card type.
    pub fn is(&self, t: CardType) -> bool {
        self.types.contains(&t)
    }
}
