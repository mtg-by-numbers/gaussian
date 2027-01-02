// group: ActsHeard + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::acts_heard`: wrong engines and wrong compiles of a trigger on an act of a
//! player or of one object: a search, a discover, an investigate, a won clash, a gift, a Ring-bearer chosen, a
//! creature that evolved (CR 603.2, 701.23a, 701.57b, 701.16a, 701.30d, 702.174c, 701.54a, 702.100b).

group! {
    ActsHeard;
    /// No act is recorded by a program (wrong, CR 603.2).
    ActNotRecorded,
    /// A creature evolves though no counter was put on it (wrong, CR 702.100b).
    EvolvesWithoutACounter,
    /// A search of the player's own library is not heard (wrong, CR 701.23a).
    SearchNotHeard,
    /// Two searches before one shuffle are two (wrong, CR 701.23h).
    EachSearchIsItsOwn,
    /// The search of a branch that was not taken counts as one before (CR 608.2c).
    UntakenBranchSearched,
    /// Any ability that a player activates is a craft ability (wrong, CR 702.167a).
    CraftingIsAnyActivation,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SearchNotHeard, "search-not-heard"),
    (M::EachSearchIsItsOwn, "each-search-is-its-own"),
    (M::UntakenBranchSearched, "untaken-branch-searched"),
    (M::CraftingIsAnyActivation, "crafting-is-any-activation"),
];

/// The toggle a wrong compile turns on in `gx_compile::toggle`; an engine point has none.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::ActNotRecorded => Some("act-not-recorded"),
        M::EvolvesWithoutACounter => Some("evolves-without-a-counter"),
        M::SearchNotHeard
        | M::EachSearchIsItsOwn
        | M::UntakenBranchSearched
        | M::CraftingIsAnyActivation => None,
    }
}

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ActNotRecorded,
        &["701.16a", "701.30d", "701.54a", "702.100b", "702.174c"],
        &[
            "a-real-creature-investigates-once-more-the-first-time-each-turn",
            "a-real-enchantment-draws-for-a-clash-of-another-player-that-its-player-wins",
            "a-real-enchantment-pays-life-for-a-card-each-time-a-ring-bearer-is-chosen",
            "a-real-creature-that-evolves-puts-counters-on-the-others-with-one",
            "a-real-creature-draws-for-a-gift-its-player-gives",
        ],
    ),
    (
        M::ActNotRecorded,
        &["701.61a"],
        &[
            "a-real-creature-grows-as-its-controller-forages-with-a-food",
            "a-real-creature-grows-as-its-controller-forages-with-three-cards",
        ],
    ),
    (
        M::EvolvesWithoutACounter,
        &["702.100b"],
        &["a-real-creature-that-gets-no-counter-does-not-evolve"],
    ),
    (
        M::SearchNotHeard,
        &["701.23a"],
        &["a-real-creature-gains-life-and-a-card-as-an-opponent-searches"],
    ),
    (
        M::EachSearchIsItsOwn,
        &["701.23h"],
        &["a-real-spell-that-searches-twice-before-it-shuffles-is-one-search"],
    ),
    (
        M::UntakenBranchSearched,
        &["701.23a"],
        &["a-real-creature-that-searches-the-library-as-well-is-heard"],
    ),
    (
        M::CraftingIsAnyActivation,
        &["702.167a"],
        &["a-real-helper-exiled-for-anything-but-a-craft-gives-nothing"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ActNotRecorded, "gx-compile::routine::acts"),
    (M::EvolvesWithoutACounter, "gx-compile::routine::acts"),
    (M::SearchNotHeard, "gx-core::exec::choice"),
    (M::EachSearchIsItsOwn, "gx-core::exec::choice"),
    (M::CraftingIsAnyActivation, "gx-core::control::cause"),
];
