// group: TappedAlready + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::tapped_already`: the engine points for an "enters tapped" effect on what enters tapped already
//! (`gx-core::replace::alike`; CR 616.1f, 614.1d). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    TappedAlready;
    /// A second "enters tapped" is ordered although it changes nothing (wrong, CR 616.1f).
    TappedAlreadyOrdered,
    /// It is left out although an "enters untapped" still applies (wrong, CR 616.1f: the last of them decides).
    TappedAlreadyIgnoresUntapped,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TappedAlreadyOrdered, "tapped-already-is-ordered"),
    (M::TappedAlreadyIgnoresUntapped, "tapped-already-ignores-untapped"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TappedAlreadyOrdered,
        &["616.1f"],
        &["a-creature-that-enters-tapped-already-is-not-ordered-with-a-second-such-effect"],
    ),
    (
        M::TappedAlreadyIgnoresUntapped,
        &["616.1f"],
        &["a-land-that-enters-tapped-already-is-still-ordered-beside-an-enters-untapped"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TappedAlreadyOrdered, "gx-core::replace"),
    (M::TappedAlreadyIgnoresUntapped, "gx-core::replace"),
];
