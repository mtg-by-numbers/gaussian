// group: SearchZones + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::search_zones`: a search of a library, a graveyard and a hand in one
//! list (CR 701.23a, 701.23b, 701.24a). The wrong compiles are branches in `gx-compile::routine::library::zones`
//! behind `toggle::on("name")` ([`toggle`] names them); the engine points are one-line wrong branches in
//! `gx-core::control::choose::library` behind `gx_state::mutant::on("name")`, compiled in a debug build only.

group! {
    SearchZones;
    /// "If you search your library this way" is always true (wrong, CR 701.24a, 608.2c).
    SearchAlwaysShuffles,
    /// The library is shuffled only when a card was found in it (wrong, CR 701.24a).
    SearchShufflesOnlyOnLibraryFind,
    /// The library is never searched (wrong, CR 701.23a).
    SearchGraveyardOnly,
    /// A searched library has to give up a card (wrong, CR 701.23b).
    SearchForcedToFind,
    /// The hand is left out (wrong, CR 701.23a).
    SearchZonesWithoutHand,
    /// A match in a public graveyard may be missed (wrong, CR 400.2, 701.23b).
    SearchGraveyardMayFail,
    /// Every player sees the searched library (wrong, CR 701.23a).
    SearchShowsLibraryToAll,
    /// A library that is not searched is looked at (wrong, CR 401.2).
    SearchLooksThoughDeclined,
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SearchShowsLibraryToAll, "search-shows-library-to-all"),
    (
        M::SearchLooksThoughDeclined,
        "search-looks-though-declined",
    ),
];

/// No mutation here is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const DECLINED: &str = "a-library-that-is-not-searched-stays-unseen-and-unshuffled";
const YARD: &str = "a-searched-library-is-shuffled-though-the-card-came-from-the-graveyard";
const NOTHING: &str = "a-search-of-a-library-and-a-graveyard-may-find-nothing";
const FOUND: &str = "only-the-searcher-sees-the-library-of-a-search-of-two-zones";
const HAND: &str = "a-search-of-a-hand-that-spares-the-library-may-find-nothing";
const KINDS: &str = "a-search-of-three-zones-takes-one-card-of-each-of-two-names";

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::SearchAlwaysShuffles, &["701.24a"], &[DECLINED]),
    (
        M::SearchShufflesOnlyOnLibraryFind,
        &["701.24a", "701.23b"],
        &[YARD, NOTHING],
    ),
    (M::SearchGraveyardOnly, &["701.23a"], &[YARD, FOUND]),
    (M::SearchForcedToFind, &["701.23b"], &[NOTHING]),
    (
        M::SearchZonesWithoutHand,
        &["701.23a", "701.23b"],
        &[HAND, KINDS],
    ),
    (M::SearchGraveyardMayFail, &["701.24a"], &[DECLINED]),
    (M::SearchShowsLibraryToAll, &["701.23a"], &[YARD, FOUND]),
    (M::SearchLooksThoughDeclined, &["701.24a"], &[DECLINED]),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::SearchAlwaysShuffles,
        "gx-compile::routine::library::zones",
    ),
    (
        M::SearchShufflesOnlyOnLibraryFind,
        "gx-compile::routine::library::zones",
    ),
    (
        M::SearchGraveyardOnly,
        "gx-compile::routine::library::zones",
    ),
    (M::SearchForcedToFind, "gx-compile::routine::library::zones"),
    (
        M::SearchZonesWithoutHand,
        "gx-compile::routine::library::zones",
    ),
    (
        M::SearchGraveyardMayFail,
        "gx-compile::routine::library::zones",
    ),
    (
        M::SearchShowsLibraryToAll,
        "gx-core::control::choose::library",
    ),
    (
        M::SearchLooksThoughDeclined,
        "gx-core::control::choose::library::zones",
    ),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle` (`None` for an engine point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::SearchAlwaysShuffles => Some("search-always-shuffles"),
        M::SearchShufflesOnlyOnLibraryFind => Some("search-shuffles-only-on-library-find"),
        M::SearchGraveyardOnly => Some("search-graveyard-only"),
        M::SearchForcedToFind => Some("search-forced-to-find"),
        M::SearchZonesWithoutHand => Some("search-zones-without-hand"),
        M::SearchGraveyardMayFail => Some("search-graveyard-may-fail"),
        M::SearchShowsLibraryToAll | M::SearchLooksThoughDeclined => None,
    }
}
