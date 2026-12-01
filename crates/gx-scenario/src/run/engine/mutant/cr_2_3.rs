//! `gx-scenario::run::engine::mutant::cr_2_3`: the mutations of the parts of
//! a card and the card types (CR 200 to 315): the card table read wrongly
//! (`program::row`, through [`face`] and [`timing`]), a fixture, never a game.

use super::Mutation;
use gx_prog::spell::Timing;
use gx_view::ce::part::{Face, attach};

const CREATURE: u16 = 1 << 3;
const INSTANT: u16 = 1 << 6;
const SORCERY: u16 = 1 << 13;
const ARTIFACT: u16 = 1 << 0;
const LEGENDARY: u8 = 1 << 1;
const PLANESWALKER: u16 = 1 << 11;
/// Conspiracy, land, phenomenon, plane, scheme, vanguard.
const UNCASTABLE: u16 = 1 << 2 | 1 << 8 | 1 << 9 | 1 << 10 | 1 << 12 | 1 << 14;

group! {
    Cr23;
    /// No card is legendary: the legend rule never fires (CR 205.4d).
    LegendsDemoted,
    /// A creature's printed power reads one too high (CR 302.4a, 302.4c).
    PowerOffByOne,
    /// A creature's printed toughness reads one too high (CR 302.4b, 302.7).
    ToughnessOffByOne,
    /// No card is a creature: nothing attacks or blocks (CR 302.5).
    NoCreatureTypes,
    /// A creature spell resolves as an instant does: to the graveyard (CR 302.2).
    CreatureSpellFizzles,
    /// An instant or sorcery spell resolves as an artifact does: onto the
    /// battlefield (CR 304.2, 307.2).
    SpellsStayOnBattlefield,
    /// An instant is cast only at sorcery timing (CR 304.1).
    InstantsAreSorceries,
    /// An Aura is no Aura: enchanting nothing, it stays (CR 303.4c).
    AurasNeverFall,
    /// Equipment are Auras: attached illegally, one goes to the graveyard (CR 301.5c).
    EquipmentFalls,
    /// An Aura may enchant any permanent (CR 303.4j).
    AurasEnchantAnything,
    /// No card is a planeswalker: nothing attacks one, damage to it removes
    /// no loyalty and 0 loyalty is ignored (CR 306.6, 306.8, 306.9).
    NoPlaneswalkerTypes,
    /// A planeswalker is cast at instant speed (CR 306.1).
    PlaneswalkersAtInstantSpeed,
    /// A land, plane, phenomenon, scheme, vanguard or conspiracy card is an
    /// artifact: it can be cast (CR 305.9, 311.2, 312.2, 313.2, 314.2, 315.3).
    UncastableAreCastable,
    /// No creature, instant or sorcery has subtypes (CR 302.3, 304.3, 307.3).
    SpellTypesDropped,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::LegendsDemoted, &["205.4d"]),
    (M::PowerOffByOne, &["302.4a", "302.4c"]),
    (M::ToughnessOffByOne, &["302.4b", "302.7"]),
    (M::NoCreatureTypes, &["302.5"]),
    (M::CreatureSpellFizzles, &["302.2"]),
    (M::SpellsStayOnBattlefield, &["304.2", "307.2"]),
    (M::InstantsAreSorceries, &["304.1"]),
    (M::AurasNeverFall, &["303.4c"]),
    (M::EquipmentFalls, &["301.5", "301.5c"]),
    (M::AurasEnchantAnything, &["303.4j"]),
    (M::NoPlaneswalkerTypes, &["306.6", "306.8", "306.9"]),
    (M::PlaneswalkersAtInstantSpeed, &["306.1"]),
    (
        M::UncastableAreCastable,
        &["305.9", "311.2", "312.2", "313.2", "314.2", "315.3"],
    ),
    (M::SpellTypesDropped, &["302.3", "304.3", "307.3"]),
];

/// A face as the mutation reads it, after the attachment kind is set.
pub(in crate::run::engine) fn face(f: &mut Face, m: Mutation) {
    match m {
        Mutation::LegendsDemoted => f.supertypes &= !LEGENDARY,
        Mutation::PowerOffByOne if f.types & CREATURE != 0 => f.power += 1,
        Mutation::ToughnessOffByOne if f.types & CREATURE != 0 => f.toughness += 1,
        Mutation::NoCreatureTypes => f.types &= !CREATURE,
        Mutation::CreatureSpellFizzles if f.types & CREATURE != 0 => f.types = INSTANT,
        Mutation::SpellsStayOnBattlefield if f.types & (INSTANT | SORCERY) != 0 => {
            f.types = ARTIFACT;
        }
        Mutation::AurasNeverFall if f.attach == attach::AURA => f.attach = attach::NONE,
        Mutation::EquipmentFalls if f.attach == attach::EQUIPMENT => f.attach = attach::AURA,
        Mutation::AurasEnchantAnything if f.attach == attach::AURA => f.enchant = 0,
        Mutation::NoPlaneswalkerTypes => f.types &= !PLANESWALKER,
        Mutation::UncastableAreCastable if f.types & UNCASTABLE != 0 => {
            f.types = (f.types & !UNCASTABLE) | ARTIFACT;
        }
        _ => {}
    }
}

/// The module each declared wrong engine breaks (`Mutation::homes`).
pub const HOMES: &[(M, &str)] = &[
    // An Aura card keeps no attach kind: the state-based action never sees it.
    (M::AurasNeverFall, "gx-core::control::sba"),
    // An Equipment card reads as an Aura: the attach legality check fails.
    (M::EquipmentFalls, "gx-core::exec"),
    // An Aura card has no enchant restriction: the attach op accepts any host.
    (M::AurasEnchantAnything, "gx-core::exec"),
];

/// A spell's timing as the mutation reads it.
pub(in crate::run::engine) fn timing(t: Timing, types: u16, m: Mutation) -> Timing {
    match m {
        Mutation::InstantsAreSorceries => Timing::Sorcery,
        Mutation::PlaneswalkersAtInstantSpeed if types & PLANESWALKER != 0 => Timing::Instant,
        _ => t,
    }
}
