// group: SearchZones + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::search_zones`: a search of a library, a graveyard and a hand in one
//! list (CR 701.23a, 701.23b, 701.24a). The wrong compiles are branches in `gx-compile::routine::library::zones`
//! behind `toggle::on("name")` ([`toggle`] names them); the engine points are one-line wrong branches in
//! `gx-core::control::choose::library` behind `gx_state::mutant::on("name")`, compiled in a debug build only.

#![allow(clippy::enum_variant_names)]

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
    /// A player whose library another player searches sees it too (wrong, CR 701.23a).
    SearchOwnerLooks,
    /// An optional multi-zone search runs without asking (wrong, CR 608.2d, 701.24a).
    SearchMayForced,
    /// "For each card exiled from their hand this way" counts the cards of every zone (wrong, CR 608.2h).
    HandExileCountsEveryZone,
    /// A search ignores a rule that keeps it to the top cards of the library (wrong, CR 701.23, 614.1a).
    SearchTopIgnored,
    /// A rule that keeps an opponent's search to the top cards keeps its own controller's too (wrong, CR 109.5).
    SearchTopOwnToo,
    /// The top-cards limit also cuts a look or a kept set (wrong, CR 701.23a).
    SearchTopCutsLook,
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SearchShowsLibraryToAll, "search-shows-library-to-all"),
    (
        M::SearchLooksThoughDeclined,
        "search-looks-though-declined",
    ),
    (M::SearchOwnerLooks, "search-owner-looks"),
    (M::SearchTopIgnored, "search-top-ignored"),
    (M::SearchTopOwnToo, "search-top-own-too"),
    (M::SearchTopCutsLook, "search-top-cuts-a-look"),
];

/// No mutation here is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const DECLINED: &str = "a-library-that-is-not-searched-stays-unseen-and-unshuffled";
const YARD: &str = "a-searched-library-is-shuffled-though-the-card-came-from-the-graveyard";
const NOTHING: &str = "a-search-of-a-library-and-a-graveyard-may-find-nothing";
const FOUND: &str = "only-the-searcher-sees-the-library-of-a-search-of-two-zones";
const HAND: &str = "a-search-of-a-hand-that-spares-the-library-may-find-nothing";
const KINDS: &str = "a-search-of-three-zones-takes-one-card-of-each-of-two-names";
const TARGET: &str = "a-target-player-searches-their-own-library-and-graveyard";
const EMPTY: &str = "an-empty-library-can-be-searched-beside-a-graveyard";
const NOMATCH: &str = "a-search-of-two-zones-with-no-match-shuffles-only-when-library-searched";
const ALLTHREE: &str = "a-search-of-three-zones-offers-the-same-card-in-each-zone";
const TRIGGERS: &str = "a-card-found-in-a-graveyard-triggers-entry-and-leaving";
const OTHER: &str = "a-real-search-of-another-library-shows-it-to-the-searcher-alone";
const CMDR: &str = "a-commander-in-a-graveyard-is-found-while-command-zone-is-unsearched";
const MANDATORY: &str = "a-mandatory-search-of-library-and-graveyard-must-find-a-graveyard-card";
const MAYDEC: &str = "declining-a-may-search-asks-nothing-more-and-shuffles-nothing";

const FROM_HAND: &[&str] = &[
    "a-real-spell-exiles-up-to-four-cards-of-a-name-and-the-hand-is-drawn-again",
    "a-real-spell-exiles-any-number-of-cards-of-a-name-and-some-may-be-left-in-the-hand",
    "a-real-spell-gives-its-target-a-creature-token-for-each-card-exiled-from-their-hand",
    "a-real-artifact-exiled-as-a-cost-counts-the-cards-its-search-took-from-the-hand",
    "a-real-spell-exiles-a-permanent-and-its-namesakes-and-its-controller-draws-for-the-hand",
    "a-real-counterspell-exiles-the-spells-namesakes-and-its-controller-draws-for-the-hand",
];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SearchAlwaysShuffles,
        &["701.24a"],
        &[DECLINED, NOMATCH, CMDR],
    ),
    (
        M::SearchShufflesOnlyOnLibraryFind,
        &["701.24a", "701.23b"],
        &[YARD, NOTHING, EMPTY, NOMATCH, TRIGGERS],
    ),
    (
        M::SearchGraveyardOnly,
        &["701.23a"],
        &[YARD, TARGET, ALLTHREE, MANDATORY],
    ),
    (M::SearchForcedToFind, &["701.23b"], &[NOTHING]),
    (
        M::SearchZonesWithoutHand,
        &["701.23a", "701.23b"],
        &[HAND, KINDS, ALLTHREE],
    ),
    (
        M::SearchGraveyardMayFail,
        &["701.24a", "701.23a"],
        &[DECLINED, CMDR, MANDATORY],
    ),
    (
        M::SearchShowsLibraryToAll,
        &["701.23a"],
        &[YARD, FOUND, TARGET, ALLTHREE, MANDATORY],
    ),
    (
        M::SearchLooksThoughDeclined,
        &["701.24a"],
        &[DECLINED, NOMATCH],
    ),
    (M::SearchOwnerLooks, &["701.23a"], &[OTHER]),
    (M::SearchMayForced, &["701.24a"], &[MAYDEC]),
    (M::HandExileCountsEveryZone, &["608.2h"], FROM_HAND),
    (M::SearchTopIgnored, &["701.23"], &["an-opponents-search-takes-only-the-top-four-cards"]),
    (M::SearchTopOwnToo, &["701.23"], &["an-own-search-is-not-touched-by-the-top-four-rule"]),
    (
        M::SearchTopCutsLook,
        &["701.23a"],
        &["an-opponent-looks-at-five-cards-all-five-offered"],
    ),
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
    (M::SearchOwnerLooks, "gx-core::control::choose::library"),
    (M::SearchMayForced, "gx-compile::routine::flow::may"),
    (
        M::HandExileCountsEveryZone,
        "gx-front::lower::library::zones",
    ),
    (M::SearchTopIgnored, "gx-core::control::choose::library"),
    (M::SearchTopOwnToo, "gx-core::control::player_rules"),
    (M::SearchTopCutsLook, "gx-core::exec::choice::library"),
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
        M::SearchMayForced => Some("search-may-forced"),
        M::HandExileCountsEveryZone => Some("hand-exile-counts-every-zone"),
        M::SearchShowsLibraryToAll
        | M::SearchLooksThoughDeclined
        | M::SearchOwnerLooks
        | M::SearchTopIgnored
        | M::SearchTopOwnToo
        | M::SearchTopCutsLook => None,
    }
}
