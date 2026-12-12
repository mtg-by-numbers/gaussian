// group: SearchUpTo + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::search_up_to`: the wrong compile of a
//! search for up to a counted number of cards (CR 107.3, 701.23a), a branch
//! in `gx-compile` behind `toggle::on("name")` ([`toggle`] names it).

group! {
    SearchUpTo;
    /// The counted maximum is read as 1, whatever the count is (wrong,
    /// CR 107.3, 701.23a).
    SearchUpToReadsOne,
    /// The counted maximum is read as any number, whatever the count is
    /// (wrong, CR 107.3, 701.23a): a search of two cards stays open past two.
    SearchUpToReadsAny,
}

/// No mutation here is rule-wide: it applies to its scoped scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SearchUpToReadsOne,
        &["701.24a"],
        &["a-search-for-up-to-nothing-poses-no-choice-and-still-shuffles"],
    ),
    (
        M::SearchUpToReadsAny,
        &["701.23a"],
        &["a-search-for-up-to-the-tapped-creatures-you-control-takes-that-many"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::SearchUpToReadsOne, "gx-compile::routine::library"),
    (M::SearchUpToReadsAny, "gx-compile::routine::library"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::SearchUpToReadsOne => "search-up-to-reads-one",
        M::SearchUpToReadsAny => "search-up-to-reads-any",
    }
}
