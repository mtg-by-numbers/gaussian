//! `gx-scenario::run::engine::mutant::eng_pending_lki`: the engine point for
//! the last known information a pending trigger's target test reads (CR
//! 603.3d, 603.10a, 608.2h). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngPendingLki;
    /// A dies trigger's target test, run before the ability is put on the
    /// stack, reads no last known information for "this creature's power":
    /// the departed source has no value, so no card is a legal target and the
    /// trigger is removed (CR 603.3d, 603.10a, 608.2h).
    PendingTargetTestDropsSourceLki,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::PendingTargetTestDropsSourceLki,
    "pending-target-test-drops-source-lki",
)];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::PendingTargetTestDropsSourceLki,
    &["608.2h"],
    &["a-dies-trigger-compares-mana-value-with-the-departed-creatures-power"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::PendingTargetTestDropsSourceLki,
    "gx-core::filter_cx::read",
)];
