// group: EngDescended + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_descended`: the engine points for
//! the this-turn descended tally (CR 700.11). A variant is a one-line wrong
//! branch in `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    EngDescended;
    /// A token put into a graveyard counts as a permanent card (CR 700.11,
    /// 111.7).
    DescendedCountsTokens,
    /// Only a permanent card that dies, from the battlefield, counts; a
    /// discarded or milled one does not (CR 700.11).
    DescendedOnlyFromBattlefield,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DescendedCountsTokens, "descended-counts-tokens"),
    (
        M::DescendedOnlyFromBattlefield,
        "descended-only-from-battlefield",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DescendedCountsTokens,
        &["700.11"],
        &["a-permanent-card-put-into-a-graveyard-from-anywhere-descends"],
    ),
    (
        M::DescendedOnlyFromBattlefield,
        &["700.11"],
        &["a-permanent-card-put-into-a-graveyard-from-anywhere-descends"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DescendedCountsTokens, "gx-core::act::tally"),
    (M::DescendedOnlyFromBattlefield, "gx-core::act::tally"),
];
