//! `gx-scenario::run::engine::mutant::lo7_more`: engine points for the Aura
//! attachment limits (CR 303.4d). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    Lo7More;
    /// An Aura that is also a creature keeps what it enchants (CR 303.4d).
    AuraCreatureEnchants,
    /// An Equipment that is also a creature equips a creature (CR 301.5c).
    EquipmentCreatureEquips,
    /// An Equipment that can be attached only to some creatures equips and stays on any (wrong, CR 301.5).
    EquipmentTakesAnyCreature,
    /// An Equipment that becomes a creature stays attached (CR 301.5c).
    EquipmentCreatureStays,
    /// An Aura stays on a host its enchant filter no longer matches (CR 704.5m).
    AuraEnchantFilterIgnored,
    /// An attach effect aimed at its own Aura strips the Aura off its host (CR 303.4d).
    AuraAttachesItself,
    /// An attach effect aimed at a host the Aura's enchant ability does not
    /// name attaches anyway, the Aura then falling off (CR 702.5a, 701.3b).
    EffectAttachIgnoresEnchant,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AuraCreatureEnchants, "aura-creature-enchants"),
    (M::EquipmentCreatureEquips, "equipment-creature-equips"),
    (M::EquipmentTakesAnyCreature, "equipment-takes-any-creature"),
    (M::EquipmentCreatureStays, "equipment-creature-stays"),
    (M::AuraEnchantFilterIgnored, "enchant-filter-ignored"),
    (M::AuraAttachesItself, "aura-attaches-itself"),
    (M::EffectAttachIgnoresEnchant, "effect-attach-ignores-enchant"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    // An Equipment put onto the battlefield attached to a land enters
    // attached (it replaced the fixture `EquipmentAttachesAnywhere`).
    (
        M::EffectAttachIgnoresEnchant,
        &["301.5e"],
        &["an-equipment-put-onto-a-land-enters-unattached"],
    ),
    (
        M::AuraCreatureEnchants,
        &["303.4d"],
        &["an-aura-that-is-also-a-creature-enchants-nothing"],
    ),
    (
        M::EquipmentCreatureEquips,
        &["301.5c"],
        &["an-equipment-creature-cannot-equip"],
    ),
    (
        M::EquipmentTakesAnyCreature,
        &["704.5n"],
        &["a-real-equipment-for-tough-creatures-only-stays-on-no-other"],
    ),
    (
        M::EquipmentCreatureStays,
        &["301.5c"],
        &["an-equipment-that-becomes-a-creature-falls-off"],
    ),
    (
        M::AuraEnchantFilterIgnored,
        &["704.5m"],
        &["an-aura-enchants-only-a-tapped-creature-and-falls-off-when-it-untaps"],
    ),
    (
        M::AuraAttachesItself,
        &["303.4d"],
        &["an-aura-cannot-enchant-itself"],
    ),
    (
        M::EffectAttachIgnoresEnchant,
        &["702.5"],
        &["attach-to-an-illegal-object-does-nothing"],
    ),
    (
        M::EffectAttachIgnoresEnchant,
        &["702.5a"],
        &["a-real-aura-can-enchant-only-what-its-enchant-ability-names"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AuraCreatureEnchants, "gx-view::sba_cand::attach"),
    (M::EquipmentCreatureEquips, "gx-view::sba_cand::attach"),
    (M::EquipmentTakesAnyCreature, "gx-view::sba_cand::attach"),
    (M::EquipmentCreatureStays, "gx-view::sba_cand::attach"),
    (M::AuraEnchantFilterIgnored, "gx-view::sba_cand::attach"),
    // The point sits in the attach effect; the row names the rule's whole
    // mechanism at the state-based action it ends in.
    (M::AuraAttachesItself, "gx-core::exec::attach"),
    (M::AuraAttachesItself, "gx-view::sba_cand::attach"),
    (M::EffectAttachIgnoresEnchant, "gx-core::exec::attach"),
    (M::EffectAttachIgnoresEnchant, "gx-core::exec"),
];
