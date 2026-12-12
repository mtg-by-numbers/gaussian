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
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::SearchPairTakesTwoOfOneKind,
    "search-pair-takes-two-of-one-kind",
)];

/// No mutation here is rule-wide: it applies to its scoped scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::SearchPairTakesTwoOfOneKind,
    &["701.23a"],
    &["a-search-for-one-card-of-each-of-two-kinds-never-offers-two-of-one-kind"],
)];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::SearchPairTakesTwoOfOneKind,
    "gx-core::control::choose::library",
)];
