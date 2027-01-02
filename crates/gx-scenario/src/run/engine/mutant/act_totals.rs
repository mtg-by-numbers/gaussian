// group: ActTotals + HOMES + SCOPED + POINTS
//! Engine points: the activation tests over a total (CR 602.5b), each a
//! one-line wrong branch in `gx-core::control::activate::costs::requires`
//! behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name
//! on for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only.

group! {
    ActTotals;
    /// A negative power adds 0 to the total instead of lowering it (CR 107.1b,
    /// 208.1).
    PowerSumClampsNegative,
    /// Every passing permanent shows a power of its own, so equal powers count
    /// more than once (CR 208.1).
    PowersCountEveryObject,
    /// The graveyard count takes every card of it, not the cards passing the
    /// leg's filter (CR 404.1).
    YardCountIgnoresFilter,
    /// Delirium counts the activator's graveyard cards, not the card types
    /// among them (CR 205.2a).
    YardTypesCountsCards,
    /// Permanent types among the graveyard count every card type (CR 110.4).
    PermanentTypesCountCardTypes,
    /// The permanent count passes the ability's own source by, so "this land
    /// entered this turn" in a union of conditions never holds (CR 602.5b).
    ControlSkipsSource,
    /// A total of loyalty counters takes each permanent once, whatever it has on it (CR 122.1).
    LoyaltyAmongCountsObjects,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::PowerSumClampsNegative, "power-sum-clamps-negative"),
    (M::PowersCountEveryObject, "powers-count-every-object"),
    (M::YardCountIgnoresFilter, "yard-count-ignores-filter"),
    (M::YardTypesCountsCards, "act-yard-types-counts-cards"),
    (
        M::PermanentTypesCountCardTypes,
        "permanent-types-count-card-types",
    ),
    (M::ControlSkipsSource, "act-control-skips-source"),
    (
        M::LoyaltyAmongCountsObjects,
        "loyalty-among-counts-objects",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PowerSumClampsNegative,
        &["602.5"],
        &["an-ability-activated-only-if-the-total-power-is-eight"],
    ),
    (
        M::PowersCountEveryObject,
        &["602.5"],
        &["an-ability-activated-only-with-three-different-powers"],
    ),
    (
        M::YardCountIgnoresFilter,
        &["602.5"],
        &["an-ability-activated-only-if-two-creature-cards-are-in-your-graveyard"],
    ),
    (
        M::YardTypesCountsCards,
        &["602.5"],
        &["a-real-delirium-ability-needs-four-card-types-in-the-graveyard"],
    ),
    (
        M::PermanentTypesCountCardTypes,
        &["602.5"],
        &["a-real-door-transforms-only-with-four-permanent-types-in-the-graveyard"],
    ),
    (
        M::ControlSkipsSource,
        &["602.5"],
        &["a-real-land-adds-colour-if-it-entered-this-turn-or-you-control-a-basic-land"],
    ),
    (
        M::LoyaltyAmongCountsObjects,
        &["602.5"],
        &["a-real-planeswalker-needs-twenty-five-loyalty-to-leave-each-opponent-one-card"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::PowerSumClampsNegative,
        "gx-core::control::activate::costs::requires",
    ),
    (
        M::PowersCountEveryObject,
        "gx-core::control::activate::costs::requires",
    ),
    (
        M::YardCountIgnoresFilter,
        "gx-core::control::activate::costs::requires",
    ),
    (
        M::YardTypesCountsCards,
        "gx-core::control::activate::costs::requires",
    ),
    (
        M::PermanentTypesCountCardTypes,
        "gx-core::control::activate::costs::requires",
    ),
    (
        M::ControlSkipsSource,
        "gx-core::control::activate::costs::requires",
    ),
    (
        M::LoyaltyAmongCountsObjects,
        "gx-core::control::activate::costs::requires",
    ),
];
