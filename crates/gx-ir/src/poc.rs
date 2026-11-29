//! `gx-ir::poc`: the front-end proof of concept's lowered card, the smallest
//! real subset (wave 6 sizing).
//!
//! This is a stand-in for the designed IR of 02 ("The IR"), not a part of
//! it: it holds exactly what the proof-of-concept lowering produces (vanilla
//! and keyword-only creatures, lands with intrinsic or one tap-for-one-mana
//! ability, one-shot spells of one effect with zero or one target) so that
//! `gx-front` (lowering) and `gx-compile` (program rows) meet on the crate
//! graph's edge (front -> ir -> compile). The real `card`, `ability` and
//! `effect` types replace it; nothing outside the proof of concept uses it.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// A card type the subset lowers (CR 300.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CardType {
    /// Artifact.
    Artifact,
    /// Creature.
    Creature,
    /// Enchantment.
    Enchantment,
    /// Instant.
    Instant,
    /// Land.
    Land,
    /// Sorcery.
    Sorcery,
}

/// A colour or colourless, the five colours in WUBRG order, then `C`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mana {
    /// White.
    W,
    /// Blue.
    U,
    /// Black.
    B,
    /// Red.
    R,
    /// Green.
    G,
    /// Colourless.
    C,
}

/// A mana cost: one count per [`Mana`] type and generic (CR 107.4, 202.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cost {
    /// Pips per mana type, WUBRG then C.
    pub pips: [u8; 6],
    /// Generic mana.
    pub generic: u8,
}

/// An evergreen keyword the subset lowers (CR 702), each with a signature
/// bit and an engine rule that reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Keyword {
    /// 702.9.
    Flying,
    /// 702.17.
    Reach,
    /// 702.7.
    FirstStrike,
    /// 702.4.
    DoubleStrike,
    /// 702.2.
    Deathtouch,
    /// 702.15.
    Lifelink,
    /// 702.19.
    Trample,
    /// 702.20.
    Vigilance,
    /// 702.10.
    Haste,
    /// 702.110.
    Menace,
    /// 702.3.
    Defender,
    /// 702.12.
    Indestructible,
    /// 702.90.
    Infect,
    /// 702.80.
    Wither,
    /// 702.36.
    Fear,
    /// 702.13.
    Intimidate,
    /// 702.28.
    Shadow,
    /// 702.31.
    Horsemanship,
    /// 702.118.
    Skulk,
    /// 702.8.
    Flash,
    /// 702.11.
    Hexproof,
    /// 702.18.
    Shroud,
}

/// What one target may be (CR 115.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// A player.
    Player,
    /// A creature.
    Creature,
    /// A permanent.
    Permanent,
    /// Any target: a creature, planeswalker, battle or player (115.4).
    Any,
}

/// Who an effect acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    /// The ability's controller.
    You,
    /// The spell's one target.
    Target,
}

/// The one effect of a one-shot spell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// The source deals `n` damage to its target (CR 120).
    Damage(u8),
    /// `who` draws `n` cards (121).
    Draw(Who, u8),
    /// `who` gains `n` life (119).
    GainLife(Who, u8),
    /// `who` loses `n` life (119).
    LoseLife(Who, u8),
    /// Destroy the target (701.8).
    Destroy,
}

/// A one-shot spell: its effect and at most one target (CR 601.2c).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spell {
    /// The target, if any.
    pub target: Option<Target>,
    /// The effect.
    pub effect: Effect,
}

/// One lowered face.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    /// Card types.
    pub types: Vec<CardType>,
    /// Basic (205.4a).
    pub basic: bool,
    /// Legendary (205.4d).
    pub legendary: bool,
    /// The mana cost, `None` for a card with none (lands).
    pub cost: Option<Cost>,
    /// Printed power and toughness of a creature.
    pub pt: Option<(i16, i16)>,
    /// Keywords, in printed order.
    pub keywords: Vec<Keyword>,
    /// Mana abilities `{T}: Add one mana of this type` (305.6, 605.1a),
    /// intrinsic or printed.
    pub taps_for: Vec<Mana>,
    /// The spell ability of an instant or sorcery.
    pub spell: Option<Spell>,
}
