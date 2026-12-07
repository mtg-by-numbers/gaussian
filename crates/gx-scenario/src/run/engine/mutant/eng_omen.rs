//! `gx-scenario::run::engine::mutant::eng_omen`: the engine points for an Omen
//! spell's resolution (CR 721.3d). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngOmen;
    /// An Omen spell resolves into exile like an Adventure, not into its
    /// owner's library (CR 721.3d, 716.3d).
    OmenToExile,
    /// An Omen spell joins its owner's library but the library is never
    /// shuffled (CR 721.3d, 701.24a).
    OmenNoShuffle,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::OmenToExile, "omen-to-exile"),
    (M::OmenNoShuffle, "omen-no-shuffle"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OmenToExile,
        &["721.3d"],
        &["an-omen-resolves-into-the-library-and-shuffles"],
    ),
    (
        M::OmenNoShuffle,
        &["721.3d"],
        &["an-omen-resolves-into-the-library-and-shuffles"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OmenToExile, "gx-core::control::resolve"),
    (M::OmenNoShuffle, "gx-core::control::resolve"),
];
