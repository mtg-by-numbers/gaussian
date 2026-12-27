// group: SearchPair + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::search_pair`: the engine point of a
//! search for one card of each of several filters (CR 701.23b, 608.2c),
//! behind `gx_state::mutant::on("name")`.

group! {
    SearchPair;
    /// The cards of a search for one card of each of several filters are
    /// offered whatever filter they pass, so a second card of one kind is
    /// found beside the first (wrong, CR 701.23b).
    SearchPairTakesTwoOfOneKind,
    /// A search for basic lands that share a land type offers any land beside
    /// the first, whatever land types they have (wrong, CR 205.3i, 305.6,
    /// 701.23b).
    SharedTypeIgnored,
    /// Two basic lands that print no land type count as sharing one, so a land
    /// with none is found beside another (wrong, CR 205.3i, 701.23b).
    TypelessLandPairs,
    /// A search for cards with different names offers a second card of a name already
    /// picked (wrong, CR 201.2c, 701.23b).
    SearchNamesMayRepeat,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::SearchPairTakesTwoOfOneKind,
        "search-pair-takes-two-of-one-kind",
    ),
    (M::SharedTypeIgnored, "search-shared-type-ignored"),
    (M::TypelessLandPairs, "search-typeless-land-pairs"),
    (M::SearchNamesMayRepeat, "search-names-may-repeat"),
];

/// No mutation here is rule-wide: it applies to its scoped scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SearchPairTakesTwoOfOneKind,
        &["701.23a"],
        &["a-search-for-one-card-of-each-of-two-kinds-never-offers-two-of-one-kind"],
    ),
    (
        M::SharedTypeIgnored,
        &["701.23a"],
        &["a-search-for-two-basic-lands-offers-only-lands-that-share-a-type"],
    ),
    (
        M::TypelessLandPairs,
        &["701.23a"],
        &["a-basic-land-with-no-type-is-found-alone"],
    ),
    (
        M::SearchNamesMayRepeat,
        &["701.23"],
        &["a-real-search-finds-cards-of-different-names-only"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::SearchPairTakesTwoOfOneKind,
        "gx-core::control::choose::library",
    ),
    (M::SharedTypeIgnored, "gx-core::control::choose::library"),
    (M::TypelessLandPairs, "gx-core::control::choose::library"),
    (M::SearchNamesMayRepeat, "gx-core::control::choose::library"),
];
