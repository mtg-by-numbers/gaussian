//! `gx-scenario::run::engine::mutant::eng_prepare`: engine points for prepared
//! permanents (CR 723.3, 723.3a, 723.3c; `docs/rules/723-prepare.md`). A variant is
//! a one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngPrepare;
    /// Becoming prepared while already prepared makes another copy of the
    /// prepare spell (CR 723.3a, 723.3c).
    PreparedTwiceCopiesTwice,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::PreparedTwiceCopiesTwice, "prepared-twice-copies-twice")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::PreparedTwiceCopiesTwice,
    &["723.3a", "723.3c"],
    &["a-prepared-permanent-has-one-copy-of-its-prepare-spell-in-exile"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::PreparedTwiceCopiesTwice,
    "gx-core::exec::prepare",
)];
