// group: CostTargets + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cost_targets`: engine points for a cost
//! modifier of "spells that target <objects>" (CR 115.1, 601.2c, 601.2f). A variant
//! is a one-line wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    CostTargets;
    /// A targeting cost modifier counts every object target of the spell, not
    /// only those that pass its filter (wrong, CR 601.2f, 113.10).
    CostTargetsFilterIgnored,
    /// A targeting cost modifier applies once however many of the spell's
    /// distinct targets pass it (wrong, CR 113.10, 118.7).
    CostTargetsCountedOnce,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CostTargetsFilterIgnored, "cost-targets-filter-ignored"),
    (M::CostTargetsCountedOnce, "cost-targets-counted-once"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CostTargetsFilterIgnored,
        &["601.2f"],
        &["a-real-spell-an-opponent-casts-at-a-flying-creature-costs-two-more"],
    ),
    (
        M::CostTargetsCountedOnce,
        &["601.2f"],
        &["a-real-spell-at-two-flying-creatures-costs-two-more-for-each"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CostTargetsFilterIgnored, "gx-core::control::cast::costmods"),
    (M::CostTargetsCountedOnce, "gx-core::control::cast::costmods"),
];
