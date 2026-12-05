//! `gx-scenario::run::engine::mutant::eng_r8`: engine points for the rules
//! chunk r8's engine fixes (CR 701.24c). A variant is a one-line wrong branch
//! behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name
//! on for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only.

group! {
    EngR8;
    /// A spell that shuffles itself into its owner's library and is exiled
    /// instead leaves that library unshuffled (CR 701.24c).
    ShuffleSkippedWhenRedirected,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::ShuffleSkippedWhenRedirected,
    "shuffle-skipped-when-redirected",
)];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ShuffleSkippedWhenRedirected,
    &["701.24c"],
    &["a-redirected-card-still-shuffles-the-library"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::ShuffleSkippedWhenRedirected,
    "gx-core::exec::zone_move",
)];
