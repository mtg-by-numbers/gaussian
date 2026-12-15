// group: EngHadToAttack + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_had_to_attack`: the engine points
//! for "had to attack" (CR 506.7). A variant is a one-line wrong branch in
//! `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

group! {
    EngHadToAttack;
    /// The declaration never sets the combatant row's had-to-attack bit, so no
    /// creature had to attack (CR 506.7).
    HadToAttackNeverSet,
    /// The declaration sets the bit for every declared attacker, so a creature
    /// that chose to attack "had to" (CR 506.7).
    HadToAttackByChoice,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::HadToAttackNeverSet, "had-to-attack-never-set"),
    (M::HadToAttackByChoice, "had-to-attack-by-choice"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::HadToAttackNeverSet,
        &["506.7"],
        &["a-creature-that-had-to-attack-is-told-from-one-that-chose-to"],
    ),
    (
        M::HadToAttackByChoice,
        &["506.7"],
        &["a-creature-that-had-to-attack-is-told-from-one-that-chose-to"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::HadToAttackNeverSet, "gx-core::control::combat::attack"),
    (M::HadToAttackByChoice, "gx-core::control::combat::attack"),
];
