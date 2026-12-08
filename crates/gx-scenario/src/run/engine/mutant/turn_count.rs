// group: TurnCount + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::turn_count`: engine points for per-object
//! this-turn counts (CR 603.2, 508.1, 508.4). A variant is a one-line wrong
//! branch in `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    TurnCount;
    /// A declared attacker skips staging its per-turn attack count, so an
    /// `OBJ_TURN_NTH` attack trigger never sees count 1 (wrong, CR 603.2,
    /// 508.1).
    AttackCountNotWritten,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::AttackCountNotWritten, "attack-count-not-written")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::AttackCountNotWritten,
    &["603.2"],
    &["a-first-attack-each-turn-counts-every-combat"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::AttackCountNotWritten,
    "gx-core::control::combat::attack_count",
)];
