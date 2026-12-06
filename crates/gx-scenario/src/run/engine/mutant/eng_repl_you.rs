//! `gx-scenario::run::engine::mutant::eng_repl_you`: the engine point for the
//! fixed `YOU` replacement relation (CR 615.1, 120.3). A variant is a one-line
//! wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

group! {
    EngReplYou;
    /// "You" also passes the permanents the player controls, so damage to
    /// the controller's creature is prevented as damage to the controller.
    ReplYouReadsObjects,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::ReplYouReadsObjects, "repl-you-reads-objects")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ReplYouReadsObjects,
    &["615.1", "120.3"],
    &["a-prevention-for-you-spares-the-creatures-you-control"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::ReplYouReadsObjects, "gx-core::replace::entering")];
