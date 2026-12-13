// group: EngZoneProofs + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_zone_proofs`: an engine point for the
//! library count of any seat (CR 401.3). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngZoneProofs;
    /// A count over a library reads only the counting ability controller's
    /// own library (CR 401.3 broken).
    LibraryCountOwnOnly,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LibraryCountOwnOnly, "library-count-own-only"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LibraryCountOwnOnly,
        &["401.3"],
        &["a-library-count-reads-every-seats-library"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LibraryCountOwnOnly, "gx-core::exec"),
];
