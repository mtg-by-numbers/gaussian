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
    /// An Equipment that becomes a creature stays attached (CR 301.5c).
    EquipmentCreatureStays,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AuraCreatureEnchants, "aura-creature-enchants"),
    (M::EquipmentCreatureEquips, "equipment-creature-equips"),
    (M::EquipmentCreatureStays, "equipment-creature-stays"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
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
        M::EquipmentCreatureStays,
        &["301.5c"],
        &["an-equipment-that-becomes-a-creature-falls-off"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AuraCreatureEnchants, "gx-view::sba_cand::attach"),
    (M::EquipmentCreatureEquips, "gx-view::sba_cand::attach"),
    (M::EquipmentCreatureStays, "gx-view::sba_cand::attach"),
];
