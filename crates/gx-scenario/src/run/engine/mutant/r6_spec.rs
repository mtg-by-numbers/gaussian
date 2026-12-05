//! `gx-scenario::run::engine::mutant::r6_spec`: engine points for the CR 1xx-7xx
//! chunk 6 spec rules. A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    R6Spec;
    /// A source filter matches only a source on the battlefield, so a spell
    /// on the stack is no source, nor for a static prevention keyed to a
    /// source's properties (CR 109.2c, 609.7c).
    SourceFilterBattlefieldOnly,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::SourceFilterBattlefieldOnly,
    "source-filter-battlefield-only",
)];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::SourceFilterBattlefieldOnly,
    &["109.2c", "609.7c"],
    &[
        "a-source-may-be-a-spell-on-the-stack",
        "a-real-creature-keyed-prevention-reads-sources-in-any-zone",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::SourceFilterBattlefieldOnly, "gx-core::replace::source")];
