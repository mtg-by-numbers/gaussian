// group: ShieldUnpreventable + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::shield_unpreventable`: the engine point for a "next time" shield that meets damage that can't be
//! prevented (`gx-core::replace::shield`; CR 615.8, 615.12). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    ShieldUnpreventable;
    /// Damage that can't be prevented uses up a "next time" shield (wrong, CR 615.12: it does not reduce a shield).
    NextTimeUsedUp,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::NextTimeUsedUp, "unpreventable-ends-next-time-shield")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::NextTimeUsedUp,
    &["615.12"],
    &["a-next-time-shield-is-not-used-up-by-unpreventable-damage"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::NextTimeUsedUp, "gx-core::replace")];
