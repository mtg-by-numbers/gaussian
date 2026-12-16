// group: EngResolutions + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_resolutions`: engine points for the
//! count of times an ability has resolved this turn (CR 603.7h, 400.7); each
//! is a wrong branch in `gx-core` behind `gx_state::mutant::on("name")`
//! (debug builds only).

group! {
    EngResolutions;
    /// A resolution is never written down, so every resolution is the ability's
    /// first (wrong, CR 603.7h).
    ResolutionNotWritten,
    /// The count is of the card's abilities, not the source's: the resolutions
    /// of every source share one count (wrong, CR 400.7, 603.7h).
    SourcesShareCount,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ResolutionNotWritten, "resolutions-not-written"),
    (M::SourcesShareCount, "resolutions-shared-by-sources"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

const SECOND: &str = "this-is-the-second-time-an-ability-has-resolved-this-turn";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::ResolutionNotWritten, &["603.7h"], &[SECOND]),
    (M::SourcesShareCount, &["603.7h"], &[SECOND]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ResolutionNotWritten, "gx-core::exec"),
    (M::SourcesShareCount, "gx-core::exec"),
];
