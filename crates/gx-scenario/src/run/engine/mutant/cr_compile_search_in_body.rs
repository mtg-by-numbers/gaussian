// group: CrCompileSearchInBody + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_search_in_body`: the wrong
//! lowering of a library search that is not the first instruction of its body
//! (CR 701.23, 608.2c) and of the found card read after its put (CR 400.7), a
//! `toggle::on("name")` branch in `gx-front` or `gx-compile` ([`toggle`] names it).

group! {
    CrCompileSearchInBody;
    /// A move of found cards reads the first search the ability walked, so the
    /// cards of the second of two searches in turn go to the hand, not where
    /// the text puts them (wrong, CR 701.23a, 608.2c).
    SearchResultTakesFirstSearch,
    /// The card a search found is read after its put as no object, so the
    /// instruction that reads it acts on nothing (wrong, CR 400.7, 608.2c).
    FoundReadIsEmpty,
    /// The card a search put into a graveyard or a hand is read after its put
    /// as the card that left the library, an object that no longer exists, so
    /// the test of "it" fails (wrong, CR 400.7, 608.2c).
    FoundReadIsTheOldObject,
    /// The card a search put into a graveyard is read only there, so one that was exiled instead is
    /// no card for the instructions after it (wrong, CR 400.7j, 614.6).
    FoundReadOnlyInTheGraveyard,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SearchResultTakesFirstSearch,
        &["701.23"],
        &["two-players-search-in-turn-and-the-first-may-decline"],
    ),
    (
        M::FoundReadIsEmpty,
        &["701.23"],
        &[
            "a-land-found-by-its-own-search-is-read-by-the-next-instruction-as-the-new-object",
            "a-spell-that-searches-then-animates-the-found-land-reads-the-new-object",
        ],
    ),
    (
        M::FoundReadIsTheOldObject,
        &["701.23"],
        &["a-real-search-that-finds-a-sorcery-puts-a-counter-on-its-creature"],
    ),
    (
        M::FoundReadOnlyInTheGraveyard,
        &["400.7j"],
        &[
            "a-real-dragon-becomes-the-found-card-that-was-exiled-instead",
            "a-real-dragon-becomes-its-commander-that-was-exiled-instead",
            "a-real-search-reads-the-sorcery-that-was-exiled-instead",
        ],
    ),
];

/// The module each wrong lowering breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::SearchResultTakesFirstSearch, "gx-front::lower::library"),
    (M::FoundReadIsEmpty, "gx-compile::routine::library"),
    (M::FoundReadIsTheOldObject, "gx-compile::routine::library"),
    (M::FoundReadOnlyInTheGraveyard, "gx-compile::routine::library"),
];

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::SearchResultTakesFirstSearch => "search-result-takes-first-search",
        M::FoundReadIsEmpty => "found-read-is-empty",
        M::FoundReadIsTheOldObject => "found-read-is-the-old-object",
        M::FoundReadOnlyInTheGraveyard => "found-read-only-in-the-graveyard",
    }
}
