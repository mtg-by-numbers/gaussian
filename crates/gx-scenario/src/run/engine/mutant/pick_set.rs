// group: PickSet + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::pick_set`: the wrong engines of objects
//! picked out of a set by a player or at random and kept for the instructions
//! after it (CR 608.2c, 608.2d): engine points in `gx-core` ([`POINTS`]) and
//! wrong compiles ([`toggle`]); debug builds only.

#![allow(clippy::enum_variant_names)]

group! {
    PickSet;
    /// The first object left is picked, whatever was drawn (wrong, CR 608.2h).
    PickAtRandomTakesFirst,
    /// An object already picked can be drawn again (wrong, CR 608.2h).
    PickAtRandomRepeats,
    /// Fewer than an exact number may be picked, and "up to" asks for all of
    /// them (wrong, CR 608.2d).
    PickUpToSwapped,
    /// The first player left is chosen, whatever was drawn (wrong, CR 608.2h).
    SeatAtRandomTakesFirst,
    /// Any objects may be picked together, whatever they must differ in or may add up to (wrong, CR
    /// 608.2d).
    PickRuleIgnored,
}

/// The `gx_state::mutant::on` name each engine variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::PickAtRandomTakesFirst, "random-pick-takes-first"),
    (M::PickAtRandomRepeats, "random-pick-repeats"),
    (M::SeatAtRandomTakesFirst, "random-seat-takes-first"),
    (M::PickRuleIgnored, "pick-rule-ignored"),
];

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::PickUpToSwapped => Some("pick-up-to-swapped"),
        _ => None,
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PickAtRandomTakesFirst,
        &["608.2h"],
        &["a-real-spell-returns-two-cards-drawn-at-random"],
    ),
    (
        M::SeatAtRandomTakesFirst,
        &["608.2h", "118.12"],
        &[
            "a-real-creature-attacks-the-opponent-chance-named",
            "a-real-opponent-chance-named-may-sacrifice-to-take-no-damage",
        ],
    ),
    (
        M::PickAtRandomRepeats,
        &["608.2h"],
        &["a-real-spell-returns-two-cards-drawn-at-random"],
    ),
    (
        M::PickUpToSwapped,
        &["608.2d"],
        &["a-real-spell-returns-up-to-as-many-as-the-colours-spent"],
    ),
    (
        M::PickRuleIgnored,
        &["608.2d", "701.8a", "701.23", "201.2b", "709.4b"],
        &[
            "cards-picked-for-different-names-have-no-name-of-a-split-card-among-them",
            "a-split-card-is-picked-by-the-mana-value-of-both-halves",
            "a-real-search-finds-cards-of-different-names-only",
            "a-creature-of-each-power-is-chosen-and-the-others-are-destroyed",
            "creatures-of-different-powers-are-picked-one-of-each-power",
            "cards-of-different-mana-values-return-one-of-each",
            "permanent-cards-of-different-names-return-one-of-each",
            "picks-stay-within-their-total-mana-value",
            "picks-stay-within-the-power-the-dying-creature-had",
        ],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PickAtRandomTakesFirst, "gx-core::exec::choice"),
    (M::PickAtRandomRepeats, "gx-core::exec::choice"),
    (M::SeatAtRandomTakesFirst, "gx-core::exec::choice"),
    (M::PickUpToSwapped, "gx-compile::routine::pick"),
    (M::PickRuleIgnored, "gx-core::control::choose::rule"),
];
