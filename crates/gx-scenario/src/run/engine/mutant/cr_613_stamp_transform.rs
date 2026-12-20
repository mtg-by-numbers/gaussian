//! `gx-scenario::run::engine::mutant::cr_613_stamp_transform`: engine point for CR 613.7g (transforming or converting a double-faced permanent restamps it). A variant is a
//! one-line wrong branch in `gx-state` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    Cr613StampTransform;
    /// A double-faced permanent keeps its old timestamp when it transforms or converts (CR 613.7g).
    TransformKeepsTimestamp,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TransformKeepsTimestamp, "transform-keeps-timestamp"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TransformKeepsTimestamp,
        &["613.7g"],
        &["transforming-restamps-the-permanent"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TransformKeepsTimestamp, "gx-state::event::emit::faces"),
];
