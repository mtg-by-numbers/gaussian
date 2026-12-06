//! `gx-scenario::run::engine::mutant::rules_scn_unproven`: the engine points of
//! the rules slice for rows the rule map called unproven (CR 701.69a, heal). A
//! variant is a one-line wrong branch behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    RulesScnUnproven;
    /// Healing some of a permanent's marked damage removes all of it, so a
    /// partial heal leaves the permanent undamaged (CR 701.69a).
    HealRemovesAllDamage,
    /// Healing all of a permanent's marked damage leaves one damage marked
    /// (CR 701.69a).
    HealAllLeavesOneDamage,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::HealRemovesAllDamage, "heal-removes-all"),
    (M::HealAllLeavesOneDamage, "heal-all-leaves-one"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::HealRemovesAllDamage,
        &["701.69", "701.69a"],
        &["healing-some-damage-removes-only-that-much-marked-damage"],
    ),
    (
        M::HealAllLeavesOneDamage,
        &["701.69", "701.69a"],
        &["healing-more-than-is-marked-removes-all-marked-damage"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::HealRemovesAllDamage, "gx-core::exec::obj_ops"),
    (M::HealAllLeavesOneDamage, "gx-core::exec::obj_ops"),
];
