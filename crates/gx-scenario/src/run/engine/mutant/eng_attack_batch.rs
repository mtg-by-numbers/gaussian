//! `gx-scenario::run::engine::mutant::eng_attack_batch`: the engine point for
//! holding attack-trigger observation to the closing batch of attacker
//! declaration (CR 508.1k, 508.1m, 508.2a). A variant is a one-line wrong
//! branch behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

group! {
    EngAttackBatch;
    /// Observes each declared attacker in its own event batch instead of
    /// holding attack-trigger observation to the closing batch (CR 508.1k,
    /// 508.1m, 508.2a).
    AttackTriggerPerAttacker,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::AttackTriggerPerAttacker, "attack-trigger-per-attacker")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::AttackTriggerPerAttacker,
    &["508.1k", "508.1m", "508.2a"],
    &["attack-triggers-observe-the-whole-declaration"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::AttackTriggerPerAttacker,
    "gx-core::control::combat::attack",
)];
