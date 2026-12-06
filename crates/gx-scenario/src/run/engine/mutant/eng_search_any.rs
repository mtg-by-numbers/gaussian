//! `gx-scenario::run::engine::mutant::eng_search_any`: the engine points for a
//! search for "any number of" cards (CR 701.23a, 701.23b). A variant is a
//! one-line wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    EngSearchAny;
    /// A search for any number of cards finds at most one, as if the count
    /// word 255 meant a bound of one, though the searcher need not find every
    /// card but may find any number of them (CR 701.23b).
    SearchAnyFindsOne,
    /// A search for any number of cards must find the most it can, so the
    /// searcher cannot end it early or find none (CR 701.23b broken).
    SearchAnyMustFind,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SearchAnyFindsOne, "search-any-finds-one"),
    (M::SearchAnyMustFind, "search-any-must-find"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SearchAnyFindsOne,
        &["701.23b"],
        &["a-search-for-any-number-takes-some-or-none"],
    ),
    (
        M::SearchAnyMustFind,
        &["701.23b"],
        &["a-search-for-any-number-may-find-none"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::SearchAnyFindsOne, "gx-core::exec::library"),
    (M::SearchAnyMustFind, "gx-core::exec::library"),
];
