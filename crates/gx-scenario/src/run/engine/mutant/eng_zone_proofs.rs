// group: EngZoneProofs + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_zone_proofs`: engine points for the
//! library count of any seat (CR 401.3) and the choice of an opponent for an
//! activated ability (CR 602.3). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngZoneProofs;
    /// A count over a library reads only the counting ability controller's
    /// own library (CR 401.3 broken).
    LibraryCountOwnOnly,
    /// "Target opponent" is offered the ability's own controller too
    /// (CR 115.1c, 602.3 broken).
    OpponentTargetNamesSelf,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LibraryCountOwnOnly, "library-count-own-only"),
    (M::OpponentTargetNamesSelf, "opponent-target-names-self"),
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
    (
        M::OpponentTargetNamesSelf,
        &["602.3"],
        &["a-real-ability-taps-x-artifacts-for-its-x"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LibraryCountOwnOnly, "gx-core::exec"),
    (M::OpponentTargetNamesSelf, "gx-core::control::cast::candidates"),
];
