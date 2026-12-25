// group: RandomDiscard + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::random_discard`: the wrong engines of a
//! discard at random as an instruction (CR 701.9b): engine points in `gx-core`
//! ([`POINTS`]) and one wrong compile ([`toggle`]); debug builds only.

#![allow(clippy::enum_variant_names)]

group! {
    RandomDiscard;
    /// The first card left goes, whatever was drawn (wrong,
    /// CR 701.9b).
    RandomDiscardTakesFirst,
    /// A card already taken can be drawn again (wrong,
    /// CR 701.9b).
    RandomDiscardRepeatsACard,
    /// The player is asked which cards to discard (wrong,
    /// CR 701.9b).
    RandomDiscardAsks,
    /// Each card is a discard of its own (wrong,
    /// CR 603.2c).
    RandomDiscardCardByCard,
}

/// The `gx_state::mutant::on` name each engine variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::RandomDiscardTakesFirst, "random-discard-takes-first"),
    (
        M::RandomDiscardRepeatsACard,
        "random-discard-repeats-a-card",
    ),
    (M::RandomDiscardAsks, "random-discard-asks"),
];

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::RandomDiscardCardByCard => Some("random-discard-card-by-card"),
        _ => None,
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::RandomDiscardTakesFirst,
        &["701.9a"],
        &["a-real-random-discard-draws-each-card-from-those-left"],
    ),
    (
        M::RandomDiscardRepeatsACard,
        &["701.9a"],
        &["a-real-random-discard-draws-each-card-from-those-left"],
    ),
    (
        M::RandomDiscardAsks,
        &["701.9a"],
        &["a-real-random-discard-is-heard-for-each-card"],
    ),
    (
        M::RandomDiscardCardByCard,
        &["701.9a"],
        &["a-real-random-discard-of-two-cards-is-one-event"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::RandomDiscardTakesFirst, "gx-core::exec::discard"),
    (M::RandomDiscardRepeatsACard, "gx-core::exec::discard"),
    (M::RandomDiscardAsks, "gx-core::exec::discard"),
    (M::RandomDiscardCardByCard, "gx-compile::routine::discard"),
];
