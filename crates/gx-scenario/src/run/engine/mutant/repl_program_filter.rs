// group: ReplProgramFilter + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::repl_program_filter`: the wrong compile
//! ([`toggle`]) and the engine point ([`POINTS`]) of a replacement entry that
//! names a compiled filter row (issue 2726; CR 614.1a, 609.7, 615.1).

group! {
    ReplProgramFilter;
    /// A replacement entry's program filter row is not tested: every object and
    /// every damage source passes it (wrong, CR 614.1, 615.1).
    ReplProgramFilterIgnored,
    /// "Another source you control" compiles without "another": the static's
    /// own permanent has its damage changed too (wrong, CR 609.7, 614.1a).
    ReplAnotherForgotten,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::ReplProgramFilterIgnored, "repl-program-filter-ignored")];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ReplProgramFilterIgnored,
        &["614.1a"],
        &["a-real-another-source-you-control-deals-one-more-damage"],
    ),
    (
        M::ReplAnotherForgotten,
        &["609.7"],
        &["a-real-another-source-you-control-deals-one-more-damage"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::ReplProgramFilterIgnored,
        "gx-core::replace::program_filter",
    ),
    (
        M::ReplAnotherForgotten,
        "gx-compile::routine::m1p_dmgrepl_any",
    ),
];

/// The wrong-compile toggle a variant turns on while the oracle card table is
/// built (`None` for an engine point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::ReplProgramFilterIgnored => None,
        M::ReplAnotherForgotten => Some("repl-another-forgotten"),
    }
}
