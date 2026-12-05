//! `gx-scenario::run::engine::mutant::r5_resolve`: engine points for the
//! resolution of spells and abilities (CR 608.2). A variant is a one-line wrong
//! branch in the engine behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    R5Resolve;
    /// A colour literal in a sweep's filter also rejects a creature that has
    /// another colour, as if the test read related characteristics (CR 608.2j).
    ColourTestReadsRelated,
    /// An event-group member that stopped being a creature is skipped when the
    /// ability resolves, as if its trigger filter were tested again (CR 608.2k).
    GroupMemberRechecksType,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ColourTestReadsRelated, "colour-test-reads-related"),
    (M::GroupMemberRechecksType, "group-member-rechecks-type"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ColourTestReadsRelated,
        &["608.2j"],
        &["a-colour-filter-checks-only-that-colour"],
    ),
    (
        M::GroupMemberRechecksType,
        &["608.2k"],
        &["a-trigger-object-is-still-acted-on-after-it-stops-being-a-creature"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ColourTestReadsRelated, "gx-core::exec::each"),
    (M::GroupMemberRechecksType, "gx-core::exec::each"),
];
