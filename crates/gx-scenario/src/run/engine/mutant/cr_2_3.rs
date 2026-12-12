//! `gx-scenario::run::engine::mutant::cr_2_3`: the mutations of the parts of
//! a card and the card types (CR 200 to 315): the card table read wrongly
//! (`program::row`, through [`face`] and [`timing`]), a fixture, never a game.

use super::Mutation;
use gx_prog::spell::Timing;
use gx_view::ce::part::{Face, attach};
use gx_view::chars::kw;

const CREATURE: u16 = 1 << 3;
const ENCHANTMENT: u16 = 1 << 5;
const INSTANT: u16 = 1 << 6;
const KINDRED: u16 = 1 << 7;
const SORCERY: u16 = 1 << 13;
const ARTIFACT: u16 = 1 << 0;
const LEGENDARY: u8 = 1 << 1;
const SNOW: u8 = 1 << 3;
const PLANESWALKER: u16 = 1 << 11;
/// Conspiracy, land, phenomenon, plane, scheme, vanguard.
const UNCASTABLE: u16 = 1 << 2 | 1 << 8 | 1 << 9 | 1 << 10 | 1 << 12 | 1 << 14;

group! {
    Cr23;
    /// No card is legendary: the supertype is never read and the legend rule
    /// never fires (CR 205.4a, 205.4b, 205.4d).
    LegendsDemoted,
    /// A creature's printed power reads one too high, a token's among them
    /// (CR 200.2, 200.3, 302.4a, 302.4c).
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
    /// An Aura is no Aura: enchanting nothing, it stays, and a Role cast onto
    /// a permanent never attaches, so no older Role is replaced (CR 303.4c,
    /// 303.7, 303.7a).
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
    /// Only the first card type of a face counts, so an object with two card
    /// types is read as either alone (CR 205.2a, 205.2b, 205.2c, 300.1,
    /// 300.2a).
    FirstTypeOnly,
    /// The kindred card type is a creature: a kindred spell is a creature
    /// spell (CR 308.1, 300.2b).
    KindredIsCreature,
    /// A kindred card has no subtypes, so its creature types are not read
    /// (CR 308.2).
    KindredSubtypesDropped,
    /// The flash keyword is dropped, so a spell printed with it waits for a
    /// main phase (CR 304.5, 702.8a).
    FlashIgnored,
    /// Every artifact with a printed size is a creature, so an artifact that
    /// has not become one reads its printed P/T (CR 301.7, 301.7a, 302.4).
    VehiclesAlwaysCrewed,
    /// An artifact or enchantment spell resolves as an instant does: to its
    /// owner's graveyard (CR 301.2, 303.2).
    PermanentSpellsFizzle,
    /// No card is snow (CR 205.4g).
    SnowsDemoted,
    /// Every def row is a nameable card name, a split card's combined row
    /// among them (CR 201.4b; the row names no title id, whose other
    /// scenarios a name-space edit cannot reach).
    AnyNameAccepted,
    /// Every face has the same name id, so text that names itself matches
    /// every object (CR 201.5).
    SelfNameMeansAll,
    /// Only a card's front face is a nameable name, so a flip card's
    /// alternative name, a back face's and an Adventure's are not offered
    /// (CR 201.4c, 201.4d, 201.4f).
    BackFacesUnnamed,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
/// Claim-scoped wrong engines: CR ids and the scenario file stems each must
/// kill. 301.5c has two halves; this one is the Equipment on a non-creature.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::EquipmentFalls,
    &["301.5", "301.5c"],
    &["equipment-cannot-stay-on-a-non-creature"],
)];

pub const ALL: &[(M, &[&str])] = &[
    (M::PowerOffByOne, &["302.4c"]),
    (M::LegendsDemoted, &["205.4a", "205.4b", "205.4d"]),
    (
        M::PowerOffByOne,
        &["200.2", "200.3", "302.4a", "302.4c"],
    ),
    (M::ToughnessOffByOne, &["302.4b", "302.7"]),
    (M::NoCreatureTypes, &["302.5"]),
    (M::CreatureSpellFizzles, &["302.2"]),
    (M::SpellsStayOnBattlefield, &["304.2", "307.2"]),
    (M::InstantsAreSorceries, &["304.1"]),
    (
        M::AurasNeverFall,
        &["303.4c", "303.7", "303.7a"],
    ),
    (M::AurasEnchantAnything, &["303.4j"]),
    (M::NoPlaneswalkerTypes, &["306.6", "306.8", "306.9"]),
    (M::PlaneswalkersAtInstantSpeed, &["306.1"]),
    (
        M::UncastableAreCastable,
        &["305.9", "311.2", "312.2", "313.2", "314.2", "315.3"],
    ),
    (M::SpellTypesDropped, &["302.3", "304.3", "307.3"]),
    (
        M::FirstTypeOnly,
        &["205.2a", "205.2b", "205.2c", "300.1", "300.2", "300.2a"],
    ),
    (M::KindredIsCreature, &["300.2b", "308.1"]),
    (M::KindredSubtypesDropped, &["308.2"]),
    (M::FlashIgnored, &["304.5"]),
    (M::VehiclesAlwaysCrewed, &["301.7", "301.7a", "302.4"]),
    (M::PermanentSpellsFizzle, &["301.2", "303.2"]),
    (M::SnowsDemoted, &["205.4g"]),
    (M::AnyNameAccepted, &["201.4b"]),
    (M::SelfNameMeansAll, &["201.5"]),
    (M::BackFacesUnnamed, &["201.4c", "201.4d", "201.4f"]),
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
        Mutation::FirstTypeOnly if f.types != 0 => {
            f.types = 1 << f.types.trailing_zeros();
        }
        Mutation::KindredIsCreature if f.types & KINDRED != 0 => {
            f.types = (f.types & !KINDRED) | CREATURE;
        }
        Mutation::FlashIgnored => f.keywords &= !kw::FLASH,
        Mutation::VehiclesAlwaysCrewed
            if f.types & ARTIFACT != 0 && (f.power != 0 || f.toughness != 0) =>
        {
            f.types |= CREATURE;
        }
        Mutation::PermanentSpellsFizzle if f.types & (ARTIFACT | ENCHANTMENT) != 0 => {
            f.types = INSTANT;
        }
        Mutation::SnowsDemoted => f.supertypes &= !SNOW,
        _ => {}
    }
}

/// The module each declared wrong engine breaks (`Mutation::homes`).
pub const HOMES: &[(M, &str)] = &[
    // An Aura card keeps no attach kind: the state-based action never sees it.
    (M::AurasNeverFall, "gx-core::control::sba"),
    // A moved Aura card keeps no attach kind: the move op accepts the host.
    (M::AurasNeverFall, "gx-core::exec"),
    // A Role reads as no Role: the Role table row is never consulted.
    (M::AurasNeverFall, "gx-prog::table"),
    // An Equipment card reads as an Aura: the attach legality check and sba_cand::attach fail.
    (M::EquipmentFalls, "gx-core::exec"),
    (M::EquipmentFalls, "gx-view::sba_cand::attach"),
    // An Aura card has no enchant restriction: the attach op accepts any host.
    (M::AurasEnchantAnything, "gx-core::exec"),
    // An artifact face carries the creature bit: `chars` reads its size.
    (M::VehiclesAlwaysCrewed, "gx-view::chars"),
    // A Vehicle is a creature: the compiled crew row is never read.
    (M::VehiclesAlwaysCrewed, "gx-compile::keyword"),
    // A face's power reads one too high: `chars` derives the size.
    (M::PowerOffByOne, "gx-view::chars"),
    // An artifact or enchantment card reads as an instant: resolve reads the
    // card type before it puts the permanent onto the battlefield.
    (M::PermanentSpellsFizzle, "gx-core::control::resolve"),
];

/// A spell's timing as the mutation reads it.
pub(in crate::run::engine) fn timing(t: Timing, types: u16, m: Mutation) -> Timing {
    match m {
        Mutation::InstantsAreSorceries => Timing::Sorcery,
        Mutation::PlaneswalkersAtInstantSpeed if types & PLANESWALKER != 0 => Timing::Instant,
        _ => t,
    }
}
