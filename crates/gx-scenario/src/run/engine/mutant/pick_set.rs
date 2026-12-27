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
}

/// The `gx_state::mutant::on` name each engine variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::PickAtRandomTakesFirst, "random-pick-takes-first"),
    (M::PickAtRandomRepeats, "random-pick-repeats"),
    (M::SeatAtRandomTakesFirst, "random-seat-takes-first"),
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
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PickAtRandomTakesFirst, "gx-core::exec::choice"),
    (M::PickAtRandomRepeats, "gx-core::exec::choice"),
    (M::SeatAtRandomTakesFirst, "gx-core::exec::choice"),
    (M::PickUpToSwapped, "gx-compile::routine::pick"),
];
