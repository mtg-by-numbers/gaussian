//! `gx-ir::card`: the typed IR: a face's characteristics and abilities
//! (CR 109.3, 200 to 213).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::ability::Ability;
use crate::cost::ManaCost;
use crate::filter::{CardType, Supertype};

/// Card-frame layout (CR 709 to 723; 02-card-def.toml `layout`).
///
/// Discriminants match `gx_view::ce::part::layout` constants.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Layout {
    /// One face.
    #[default]
    Normal = 0,
    /// Two halves, faces 1 and 2; face 0 is their combination (CR 709.4).
    Split = 1,
    /// A flip card (CR 710).
    Flip = 2,
    /// A transforming double-faced card (CR 712.2).
    Transforming = 3,
    /// A modal double-faced card (CR 712.3).
    Modal = 4,
    /// A meld card (CR 713.1).
    Meld = 5,
    /// An Adventurer card (CR 716.1): face 0 the creature, face 1 the inset.
    Adventure = 6,
    /// A Prototype card (CR 719.1): face 0 normal, face 1 prototyped inset.
    Prototype = 7,
    /// A Class enchantment (CR 717.1).
    Class = 8,
    /// A Case enchantment (CR 720.1).
    Case = 9,
    /// An Omen card (CR 721.1).
    Omen = 10,
    /// A Station card (CR 722.1).
    Station = 11,
    /// A Prepare card (CR 723.1).
    Prepare = 12,
    /// A Room split enchantment (CR 709.5).
    Room = 13,
    // Rules chunk r29 (D-LABEL)
    /// A normal card with bestow (CR 702.103a): face 0 the card, face 1 the
    /// bestowed Aura (702.103b).
    Bestow = 14,
    /// A normal card with mutate (CR 702.140a): face 0 the card, face 1 the
    /// mutating creature spell.
    Mutate = 15,
}

impl Layout {
    /// Whether the faces after the first are printed on the card with names of their
    /// own (CR 709.4a, 710.1b, 712.6, 716.1, 721.1, 723.1). A prototype, a bestowed
    /// Aura and a mutating creature spell are the card itself, and a meld card's other face is another card's back.
    pub const fn names_other_faces(self) -> bool {
        matches!(
            self,
            Self::Split
                | Self::Flip
                | Self::Transforming
                | Self::Modal
                | Self::Adventure
                | Self::Omen
                | Self::Prepare
                | Self::Room
        )
    }
}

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
    /// The printed paragraph each ability came from, parallel to
    /// `abilities` (CR 603.11, 607.2h): abilities with the same nonzero
    /// number were printed in one paragraph, so a static ability and the
    /// triggered abilities after it are linked to each other and to no other
    /// ability of the face. `0` is "no paragraph recorded" and an empty or short list
    /// records none for the abilities past it: such an ability is linked as
    /// the whole face is. Appended by owner decision 12-15 (#4923).
    pub paragraphs: Vec<u8>,
    /// The lights of an Attraction's column that are lit, number `n` at bit `n - 1`
    /// (CR 718.1); 0 for a card with no such column.
    pub lights: u8,
    /// The stickers of a sticker sheet (CR 123.2), which is no card of a deck; `None` for a card.
    pub stickers: Option<Stickers>,
}

/// A sticker sheet (CR 123.2). Its stickers are numbered in one order: three names, three of art (which
/// nothing about them tells apart), two abilities, two of a power and toughness. What sticker 6 or
/// one after it does to the object it is on is the static ability `abilities[number - 6]` of its [`Card`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stickers {
    /// The word on each name sticker (CR 123.6).
    pub names: [String; 3],
    /// The ticket cost of each sticker from 6 on (CR 123.3c); names and art have none.
    pub tickets: [u8; 4],
    /// The power and the toughness on stickers 8 and 9 (CR 123.8), as their static abilities set them.
    pub sizes: [[u8; 2]; 2],
}

impl Card {
    /// The printed paragraph of ability `i`, `0` when none is recorded.
    #[must_use]
    pub fn paragraph(&self, i: usize) -> u8 {
        self.paragraphs.get(i).copied().unwrap_or(0)
    }

    /// Whether it has the card type.
    pub fn is(&self, t: CardType) -> bool {
        self.types.contains(&t)
    }
}

#[cfg(test)]
mod tests {
    use super::Layout;

    #[test]
    fn layout_discriminants_match_program_codes() {
        assert_eq!(Layout::default(), Layout::Normal);
        assert_eq!(Layout::Normal as u8, 0);
        assert_eq!(Layout::Split as u8, 1);
        assert_eq!(Layout::Flip as u8, 2);
        assert_eq!(Layout::Transforming as u8, 3);
        assert_eq!(Layout::Modal as u8, 4);
        assert_eq!(Layout::Meld as u8, 5);
        assert_eq!(Layout::Adventure as u8, 6);
        assert_eq!(Layout::Prototype as u8, 7);
        assert_eq!(Layout::Class as u8, 8);
        assert_eq!(Layout::Case as u8, 9);
        assert_eq!(Layout::Omen as u8, 10);
        assert_eq!(Layout::Station as u8, 11);
        assert_eq!(Layout::Prepare as u8, 12);
        assert_eq!(Layout::Room as u8, 13);
        assert_eq!(Layout::Bestow as u8, 14);
        assert_eq!(Layout::Mutate as u8, 15);
    }
}
