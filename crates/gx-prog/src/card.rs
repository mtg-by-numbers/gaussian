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
///
/// The field is private so a set holds only the five colour bits: the
/// signature's colourless and multicoloured bits (5 and 6) never reach
/// [`within`](Identity::within) or [`is_empty`](Identity::is_empty).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Identity(u8);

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

    /// The set of WUBRG bits 0 to 4 of `bits`; higher bits are dropped.
    pub const fn from_bits(bits: u8) -> Identity {
        Identity(bits & 0x1F)
    }

    /// The colour bits, WUBRG in bits 0 to 4.
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// The number of colours in the set.
    pub const fn count(self) -> u32 {
        self.0.count_ones()
    }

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

/// The five basic land types (CR 305.6), one bit each. The field is private so
/// a set holds only those five bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct LandTypes(u8);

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

    /// The set of type bits 0 to 4 of `bits`; higher bits are dropped.
    pub const fn from_bits(bits: u8) -> LandTypes {
        LandTypes(bits & 0x1F)
    }

    /// The type bits, Plains to Forest in bits 0 to 4.
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// The number of basic land types in the set.
    pub const fn count(self) -> u32 {
        self.0.count_ones()
    }

    /// Whether the set is empty.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The union of two sets.
    pub const fn or(self, other: LandTypes) -> LandTypes {
        LandTypes(self.0 | other.0)
    }

    /// The colours of mana the types' intrinsic abilities add (CR 305.6).
    pub const fn mana(self) -> Identity {
        // The type bits are in WUBRG order already: Plains W, Island U, Swamp B,
        // Mountain R, Forest G.
        Identity(self.0)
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
    /// Background enchantment card; CR 702.124k also needs [`LEGENDARY`](Kinds::LEGENDARY).
    pub const BACKGROUND: Kinds = Kinds(1 << 6);
    /// Legendary Time Lord Doctor creature card with no other creature types (CR 702.124m).
    pub const TIME_LORD_DOCTOR: Kinds = Kinds(1 << 7);
    /// "Can be your commander" (CR 903.3a).
    pub const CAN_BE_COMMANDER: Kinds = Kinds(1 << 8);
    /// A static ability that has the player choose the card's colour before the
    /// game (CR 903.4b): as a commander it adds one chosen colour to the identity.
    pub const CHOOSES_COLOUR: Kinds = Kinds(1 << 9);
    /// A card with the Attraction back: it is in the supplementary Attraction deck (CR 718.2).
    pub const ATTRACTION: Kinds = Kinds(1 << 10);
    /// A sticker sheet, which is no card of the deck (CR 123.2).
    pub const STICKER_SHEET: Kinds = Kinds(1 << 11);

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

/// How many copies of a card's name a deck may hold, set by the card's own
/// text (CR 100.2a, 903.5b: the row's limit applies unless the card says otherwise).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum CopyLimit {
    /// The row's limit (basic lands exempt).
    #[default]
    Row,
    /// Any number of copies.
    Any,
    /// At most this many copies, in place of the row's limit.
    UpTo(u8),
}

/// A commander's own deck-construction ability (CR 903.5e): it applies only
/// while the card is the deck's commander, before the game. The same card in
/// the deck's other 99 changes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum CommanderBuild {
    /// No such ability.
    #[default]
    None,
    /// Cards with every one of `kinds` take `limit` in place of the row's
    /// copy limit (CR 100.2a, 903.5b).
    Copies {
        /// The kind bits a card needs.
        kinds: Kinds,
        /// Its copy limit.
        limit: CopyLimit,
    },
}

/// What the deck checks know about one card definition, computed at compile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DeckFacts {
    /// The card's name id; copy limits compare names (CR 100.2a, 903.5b).
    pub name: NameId,
    /// Colour identity (CR 903.4), union over faces (903.4d, 903.4e).
    pub identity: Identity,
    /// Colours of mana the card could produce beyond its basic land types'
    /// intrinsic abilities, which the check adds itself (CR 305.6, 903.5d).
    pub produces: Identity,
    /// Its basic land types.
    pub land_types: LandTypes,
    /// Its legality word ([15](../../../docs/hld/15-everything-in.md)).
    pub legality: Legality,
    /// Kind bits.
    pub kinds: Kinds,
    /// Its partner abilities, [`Pairing::None`] in unused slots. A card with
    /// two uses one of them when designated (CR 702.124g).
    pub pairings: [Pairing; 2],
    /// Its own copy limit, if its text sets one.
    pub copy_limit: CopyLimit,
    /// Its deck-construction ability as the deck's commander (CR 903.5e).
    pub as_commander: CommanderBuild,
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
            pairings: [Pairing::None; 2],
            copy_limit: CopyLimit::Row,
            as_commander: CommanderBuild::None,
        }
    }
}
