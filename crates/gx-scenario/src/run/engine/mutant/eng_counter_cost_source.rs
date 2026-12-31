// group: EngCounterCostSource + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_counter_cost_source`: the engine points for the source of an
//! ability whose own cost puts counters on it or removes some (CR 118.3, 601.2g, 602.2b; #6734).
//! Compiled in a debug build only.

group! {
    EngCounterCostSource;
    /// A creature whose counter an ability's cost removes can be sacrificed for the mana that pays for
    /// that ability, so nothing is left to remove the counter from (wrong, CR 118.3, 602.2b).
    CounterCostSourceGivenUp,
    /// The payment judge takes such a source for gone once the cost is paid: a mana source that counts
    /// it counts one less, and one with a condition is left out (wrong, CR 118.3, 601.2g).
    CounterCostSourceLeaves,
}

/// The name each point reads.
pub const POINTS: &[(M, &str)] = &[
    (M::CounterCostSourceGivenUp, "counter-cost-source-given-up"),
    (M::CounterCostSourceLeaves, "counter-cost-source-leaves"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CounterCostSourceGivenUp,
        &["118.3"],
        &[
            "a-creature-whose-counter-is-the-cost-is-not-sacrificed-for-its-mana",
            "a-real-creature-is-not-given-up-for-the-mana-of-a-cost-that-unattaches-its-equipment",
        ],
    ),
    (
        M::CounterCostSourceLeaves,
        &["118.3"],
        &[
            "a-creature-is-counted-for-mana-while-its-own-counter-is-still-to-be-removed",
            "a-condition-that-counts-the-source-holds-while-its-counter-is-still-to-be-removed",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::CounterCostSourceGivenUp,
        "gx-core::control::activate::costs::moved",
    ),
    (
        M::CounterCostSourceLeaves,
        "gx-core::control::activate::question",
    ),
];
