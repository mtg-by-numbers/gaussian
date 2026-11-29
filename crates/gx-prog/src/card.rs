//! `gx-prog::card`: card definitions, and the per-card facts the deck checks read.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//! Colour identity is fixed before the game (CR 903.4a): `gx-compile::layout`
//! computes it once per card definition (CR 903.4, 903.4c to 903.4e) and the
//! program keeps it here, with the card's legality word ([15](../../../docs/hld/15-everything-in.md))
//! and its pairing kind ([702-b](../../../docs/rules/702-b-multiplayer.md)).
//!
//! The 16-byte card definition record (`02-card-def`) has no spare byte, so these
//! facts are a parallel program table indexed by the same card id.

use crate::format::Legality;
use crate::table::NameId;

/// A card definition's index in the program (u16, 02 "identifiers").
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CardId(pub u16);

/// A set of the five colours, one bit each in WUBRG order: the signature's
/// colour bits 0 to 4 (02). Used for colour identity (CR 903.4) and for the
/// colours of mana a land could produce (CR 903.5d).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Identity(pub u8);

impl Identity {
    /// No colour: a colourless identity.
    pub const NONE: Identity = Identity(0);
    /// White.
    pub const W: Identity = Identity(1);
    /// Blue.
    pub const U: Identity = Identity(1 << 1);
    /// Black.
    pub const B: Identity = Identity(1 << 2);
    /// Red.
    pub const R: Identity = Identity(1 << 3);
    /// Green.
    pub const G: Identity = Identity(1 << 4);
    /// All five colours.
    pub const ALL: Identity = Identity(0x1F);

    /// The union of two sets.
    pub const fn or(self, other: Identity) -> Identity {
        Identity(self.0 | other.0)
    }

    /// Whether every colour of `self` is in `outer`.
    pub const fn within(self, outer: Identity) -> bool {
        self.0 & !outer.0 == 0
    }

    /// Whether the set is empty.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// The five basic land types (CR 305.6), one bit each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct LandTypes(pub u8);

impl LandTypes {
    /// No basic land type.
    pub const NONE: LandTypes = LandTypes(0);
    /// Plains.
    pub const PLAINS: LandTypes = LandTypes(1);
    /// Island.
    pub const ISLAND: LandTypes = LandTypes(1 << 1);
    /// Swamp.
    pub const SWAMP: LandTypes = LandTypes(1 << 2);
    /// Mountain.
    pub const MOUNTAIN: LandTypes = LandTypes(1 << 3);
    /// Forest.
    pub const FOREST: LandTypes = LandTypes(1 << 4);

    /// The colour of mana a basic land type's intrinsic ability adds (CR 305.6).
    pub const fn mana(self) -> Identity {
        // The type bits are in WUBRG order already: Plains W, Island U, Swamp B,
        // Mountain R, Forest G.
        Identity(self.0 & 0x1F)
    }
}

/// Card kind bits a deck check reads (CR 903.3, 903.12c, 702.124k, 702.124m).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Kinds(pub u16);

impl Kinds {
    /// Legendary supertype.
    pub const LEGENDARY: Kinds = Kinds(1);
    /// Basic supertype: exempt from copy limits (CR 100.2a, 903.5b).
    pub const BASIC: Kinds = Kinds(1 << 1);
    /// Creature card.
    pub const CREATURE: Kinds = Kinds(1 << 2);
    /// Vehicle card.
    pub const VEHICLE: Kinds = Kinds(1 << 3);
    /// Spacecraft card with a power/toughness box (CR 903.3).
    pub const SPACECRAFT_PT: Kinds = Kinds(1 << 4);
    /// Planeswalker card (a Brawl commander, CR 903.12c).
    pub const PLANESWALKER: Kinds = Kinds(1 << 5);
    /// Legendary Background enchantment card (CR 702.124k).
    pub const BACKGROUND: Kinds = Kinds(1 << 6);
    /// Legendary Time Lord Doctor creature card with no other creature types (CR 702.124m).
    pub const TIME_LORD_DOCTOR: Kinds = Kinds(1 << 7);
    /// "Can be your commander" (CR 903.3a).
    pub const CAN_BE_COMMANDER: Kinds = Kinds(1 << 8);

    /// Whether every bit of `k` is set.
    pub const fn has(self, k: Kinds) -> bool {
        self.0 & k.0 == k.0
    }

    /// The union of two sets.
    pub const fn or(self, k: Kinds) -> Kinds {
        Kinds(self.0 | k.0)
    }
}

/// A card's partner ability (pairing kind), compared by the deck check
/// (CR 702.124f to 702.124m).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Pairing {
    /// No partner ability.
    #[default]
    None,
    /// Partner (CR 702.124h).
    Partner,
    /// Partner with text: the id of the text (CR 702.124i).
    PartnerText(u8),
    /// Partner with a name: the other card's name id (CR 702.124j).
    PartnerWith(NameId),
    /// Choose a Background (CR 702.124k).
    ChooseBackground,
    /// Doctor's companion (CR 702.124m).
    DoctorsCompanion,
}

/// What the deck checks know about one card definition, computed at compile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DeckFacts {
    /// The card's name id; copy limits compare names (CR 100.2a, 903.5b).
    pub name: NameId,
    /// Colour identity (CR 903.4), union over faces (903.4d, 903.4e).
    pub identity: Identity,
    /// Colours of mana the card could produce, for a card with a basic land type (CR 903.5d).
    pub produces: Identity,
    /// Its basic land types.
    pub land_types: LandTypes,
    /// Its legality word ([15](../../../docs/hld/15-everything-in.md)).
    pub legality: Legality,
    /// Kind bits.
    pub kinds: Kinds,
    /// Partner ability, if any.
    pub pairing: Pairing,
}

impl DeckFacts {
    /// A card with nothing set: no identity, no kinds, legal nowhere.
    pub const fn new(name: NameId) -> DeckFacts {
        DeckFacts {
            name,
            identity: Identity::NONE,
            produces: Identity::NONE,
            land_types: LandTypes::NONE,
            legality: Legality::NONE,
            kinds: Kinds(0),
            pairing: Pairing::None,
        }
    }
}
