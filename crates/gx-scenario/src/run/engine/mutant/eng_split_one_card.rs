// group: EngSplitOneCard + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_split_one_card`: the engine points
//! for a split card being one card with two halves (CR 709.1, 709.2). A
//! variant is a one-line wrong branch behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngSplitOneCard;
    /// Drawing a split card counts it as two cards drawn (CR 709.2).
    SplitDrawCountsTwo,
    /// A split card lists casting its left half only; the right half is not
    /// a face of the card (CR 709.1).
    SplitListsOneHalf,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SplitDrawCountsTwo, "split-draw-counts-two"),
    (M::SplitListsOneHalf, "split-lists-one-half"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SplitDrawCountsTwo,
        &["709.2"],
        &["a-split-card-drawn-is-one-card"],
    ),
    (
        M::SplitListsOneHalf,
        &["709.1"],
        &["a-split-card-is-one-card-with-two-castable-halves"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::SplitDrawCountsTwo, "gx-core::exec"),
    (M::SplitListsOneHalf, "gx-core::control::cast"),
];
