// group: Cr3xxOwnB + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_3xx_own_b`: a wrong engine of its own
//! for CR 300 to 310 ids whose only kill the ledger credited to a neighbour
//! (#4806; one id per kill, #3507). Each variant turns on one `gx_state::mutant`
//! point that breaks the one rule and nothing else its scenario cites. Compiled
//! in a debug build only.

group! {
    Cr3xxOwnB;
    /// A land that is also another card type is cast as a spell (CR 300.2a).
    LandWithMoreIsCast,
    /// A kindred card is cast at sorcery speed whatever its other type (CR 300.2b).
    KindredCastAsSorcery,
    /// A Fortification stays attached to a creature (CR 301.6).
    FortificationStaysOnCreature,
    /// Damage is lethal at a creature's power, not its toughness (CR 302.7).
    LethalLineIsPower,
    /// A resolving enchantment spell goes to the graveyard (CR 303.2).
    EnchantmentSpellDies,
    /// No Aura is a Role, so a newer Role replaces nothing (CR 303.7).
    RoleSubtypeUnrecognised,
    /// An instant lists none of its subtypes (CR 304.3).
    InstantSubtypesUnlisted,
    /// A loyalty ability is offered after one was activated this turn (CR 306.5d).
    LoyaltyOfferedAgain,
    /// A land play is legal while the plays equal the limit (CR 305.2a).
    LandPlayAllowsEqual,
    /// A sorcery lists none of its subtypes (CR 307.3).
    SorcerySubtypesUnlisted,
    /// A dungeon card brought into the game is put into exile (CR 309.2b).
    DungeonCardExiled,
    /// Damage to a battle removes one defense counter (CR 310.6).
    BattleDamageRemovesOne,
    /// A Siege's controller does not choose its protector (CR 310.9a).
    SiegeProtectorNotChosen,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LandWithMoreIsCast, "land-with-another-type-castable"),
    (M::KindredCastAsSorcery, "kindred-cast-as-sorcery"),
    (M::FortificationStaysOnCreature, "fortification-stays-on-nonland"),
    (M::LethalLineIsPower, "lethal-line-is-power"),
    (M::EnchantmentSpellDies, "enchantment-spell-to-graveyard"),
    (M::RoleSubtypeUnrecognised, "role-subtype-unrecognised"),
    (M::InstantSubtypesUnlisted, "instant-subtypes-unlisted"),
    (M::LoyaltyOfferedAgain, "loyalty-listing-ignores-used"),
    (M::LandPlayAllowsEqual, "land-play-allows-equal"),
    (M::SorcerySubtypesUnlisted, "sorcery-subtypes-unlisted"),
    (M::DungeonCardExiled, "dungeon-card-exiled"),
    (M::BattleDamageRemovesOne, "battle-damage-removes-one"),
    (M::SiegeProtectorNotChosen, "siege-protector-first-opponent"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: the one CR id and the scenario stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LandWithMoreIsCast,
        &["300.2a"],
        &["an-object-with-two-card-types-matches-both-filters"],
    ),
    (
        M::KindredCastAsSorcery,
        &["300.2b"],
        &["a-kindred-spell-is-not-a-creature"],
    ),
    (
        M::FortificationStaysOnCreature,
        &["301.6"],
        &["fortify-attaches-to-a-land-at-sorcery-speed"],
    ),
    (
        M::LethalLineIsPower,
        &["302.7"],
        &["a-creatures-toughness-is-its-lethal-line"],
    ),
    (
        M::EnchantmentSpellDies,
        &["303.2"],
        &["an-artifact-spell-resolves-onto-the-battlefield"],
    ),
    (
        M::RoleSubtypeUnrecognised,
        &["303.7"],
        &["a-later-role-replaces-the-older-one"],
    ),
    (
        M::InstantSubtypesUnlisted,
        &["304.3"],
        &["a-creature-has-creature-types"],
    ),
    (
        M::LoyaltyOfferedAgain,
        &["306.5d"],
        &["a-planeswalker-activates-only-one-loyalty-ability-per-turn"],
    ),
    (M::LandPlayAllowsEqual, &["305.2a"], &["one-land-per-turn"]),
    (
        M::SorcerySubtypesUnlisted,
        &["307.3"],
        &["a-creature-has-creature-types"],
    ),
    (
        M::DungeonCardExiled,
        &["309.2b"],
        &["each-player-holds-a-dungeon-of-their-own"],
    ),
    (
        M::BattleDamageRemovesOne,
        &["310.6"],
        &["a-battle-is-attacked-and-loses-defense"],
    ),
    (
        M::SiegeProtectorNotChosen,
        &["310.9a"],
        &["siege-enters-with-chosen-opponent-protector"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LandWithMoreIsCast, "gx-core::cast"),
    (M::KindredCastAsSorcery, "gx-core::cast"),
    (M::FortificationStaysOnCreature, "gx-core::exec"),
    (M::LethalLineIsPower, "gx-view::sba_cand"),
    (M::EnchantmentSpellDies, "gx-core::control::resolve"),
    (M::RoleSubtypeUnrecognised, "gx-prog::table"),
    (M::InstantSubtypesUnlisted, "gx-view::chars"),
    (M::LoyaltyOfferedAgain, "gx-core::control::activate"),
    (M::LandPlayAllowsEqual, "gx-core::legal"),
    (M::SorcerySubtypesUnlisted, "gx-view::chars"),
    (M::DungeonCardExiled, "gx-core::exec"),
    (M::BattleDamageRemovesOne, "gx-core::exec"),
    (M::SiegeProtectorNotChosen, "gx-core::control::resolve"),
];
