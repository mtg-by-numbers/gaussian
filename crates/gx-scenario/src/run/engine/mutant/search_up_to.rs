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
    /// A counted maximum below 0 is read as 1, not held at 0 (wrong,
    /// CR 107.1b): a search of one card is posed. (With no hold at all the
    /// game stops with an error, which no scenario can expect.)
    NegativeCountReadsOne,
    /// A card found and then put on top of the shuffled library is hidden from the player who
    /// found it (wrong, CR 701.24a, 401.4).
    FoundCardLostInShuffle,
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
    (
        M::NegativeCountReadsOne,
        &["701.24a"],
        &["a-search-for-up-to-a-negative-power-poses-no-choice-and-still-shuffles"],
    ),
    (
        M::FoundCardLostInShuffle,
        &["701.24a", "401.2"],
        &[
            "a-found-card-put-on-top-after-the-shuffle-stays-known-to-its-finder",
            "a-real-find-that-could-be-three-is-one-card-and-known-to-all",
            "a-real-look-at-a-top-card-put-on-the-bottom-stays-known-to-who-looked",
        ],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::SearchUpToReadsOne, "gx-compile::routine::library"),
    (M::SearchUpToReadsAny, "gx-compile::routine::library"),
    (M::NegativeCountReadsOne, "gx-compile::routine::library"),
    (M::FoundCardLostInShuffle, "gx-compile::routine::m1p::look"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::SearchUpToReadsOne => "search-up-to-reads-one",
        M::SearchUpToReadsAny => "search-up-to-reads-any",
        M::NegativeCountReadsOne => "search-up-to-negative-reads-one",
        M::FoundCardLostInShuffle => "found-card-lost-in-shuffle",
    }
}
