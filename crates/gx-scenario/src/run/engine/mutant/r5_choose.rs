//! `gx-scenario::run::engine::mutant::r5_choose`: engine points for the
//! choices a rule leaves to a player (CR 508.5a). A variant is a one-line
//! wrong branch in the engine behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    R5Choose;
    /// Every attacking creature reads the attack target of the first attacker
    /// row as the player it attacks, so "the defending player" is one player
    /// for all of them (CR 508.5, 508.5a).
    AttackedIsFirstAttackersTarget,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::AttackedIsFirstAttackersTarget,
    "attacked-is-first-attackers-target",
)];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::AttackedIsFirstAttackersTarget,
    &["508.5", "508.5a"],
    &["each-attacker-has-its-own-defending-player"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::AttackedIsFirstAttackersTarget, "gx-core::exec::attacked_by")];
