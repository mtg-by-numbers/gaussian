// group: XCounterCost + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::x_counter_cost`: the wrong engines of a
//! removal of X counters, of "one or more" or of all of them, from the source as
//! a cost (CR 107.3a, 122.8, 601.2b, 602.2b; docs/hld/16-scenarios.md).

group! {
    XCounterCost;
    /// A removal of X counters removes one, whatever X is (CR 107.3a).
    XCountersTakesOne,
    /// "One or more counters" may be none (CR 601.2b).
    XCountersOffersNone,
    /// How many counters "all" were is not kept for the effect (CR 608.2h).
    AllCountersNotKept,
    /// An ability's exile of X cards of the graveyard exiles one, whatever X is (CR 107.3a).
    XExileTakesOne,
    /// A cost that shows X cards shows one, whatever X is (CR 107.3a, 701.20a).
    XRevealShowsOne,
    /// A cost of X energy takes one, whatever X is (CR 107.3a, 107.14).
    XEnergyPaysOne,
    /// An ability that costs X life takes 1, whatever X is (CR 107.3a, 119.4). Engine point
    /// `x-life-of-an-ability-pays-one`.
    XLifeOfAnAbilityPaysOne,
    /// A card shown for a cost can be shown for it again (CR 118.10).
    CardIsShownTwice,
    /// A payment of energy equal to a number is offered with less energy than that (CR 118.3).
    EnergyValueOfferedShort,
    /// A payment of no energy is not offered to a player who has none (CR 118.5).
    NoEnergyAsksForSome,
    /// An X that can't be 0 may be 0 (CR 107.3a).
    XMayBeNone,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::XCountersTakesOne, "x-counters-takes-one"),
    (M::XCountersOffersNone, "x-counters-offers-none"),
    (M::AllCountersNotKept, "all-counters-not-kept"),
    (M::XExileTakesOne, "x-exile-takes-one"),
    (M::XRevealShowsOne, "x-reveal-shows-one"),
    (M::XEnergyPaysOne, "x-energy-pays-one"),
    (M::XLifeOfAnAbilityPaysOne, "x-life-of-an-ability-pays-one"),
    (M::CardIsShownTwice, "card-is-shown-twice"),
    (M::EnergyValueOfferedShort, "energy-value-offered-short"),
    (M::NoEnergyAsksForSome, "no-energy-asks-for-some"),
    (M::XMayBeNone, "activated-x-may-be-none"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::XCountersTakesOne,
        &["608.2h"],
        &[
            "a-real-ability-removes-any-number-of-charge-counters",
            "a-real-creature-makes-as-many-tokens-as-the-counters-it-removes",
        ],
    ),
    (
        M::XCountersOffersNone,
        &["602.2b", "107.3"],
        &[
            "a-real-creature-with-one-weak-target-offers-one-counter-but-not-none",
            "a-real-land-becomes-a-creature-only-with-an-x-of-one-or-more",
        ],
    ),
    (
        M::AllCountersNotKept,
        &["608.2h"],
        &[
            "counters-a-mana-ability-took-are-not-among-all-the-counters-removed",
            "a-real-artifact-removes-all-its-counters-for-as-much-damage",
            "a-real-ability-that-removes-all-counters-is-copied-with-their-number",
        ],
    ),
    (
        M::XExileTakesOne,
        &["602.2b"],
        &[
            "a-real-ability-exiles-x-cards-from-the-graveyard-for-its-x",
            "a-real-ability-exiles-x-cards-for-the-x-of-its-mana-too",
            "a-real-ability-exiles-any-number-of-cards-and-counts-them",
        ],
    ),
    (
        M::XRevealShowsOne,
        &["107.3"],
        &["a-real-creature-shows-x-blue-cards-and-asks-for-x"],
    ),
    (
        M::XLifeOfAnAbilityPaysOne,
        &["602.2b", "118.3"],
        &[
            "a-real-cleric-pays-x-life-with-its-x-mana",
            "a-real-cleric-asks-for-no-more-x-than-its-player-has-life",
        ],
    ),
    (
        M::XEnergyPaysOne,
        &["107.14"],
        &["a-real-creature-draws-for-the-energy-paid-as-x"],
    ),
    (
        M::CardIsShownTwice,
        &["107.3"],
        &["a-real-creature-shows-x-blue-cards-and-asks-for-x"],
    ),
    (
        M::EnergyValueOfferedShort,
        &["107.14"],
        &["a-real-spell-asks-no-payment-of-more-energy-than-there-is"],
    ),
    (
        M::NoEnergyAsksForSome,
        &["107.14"],
        &[
            "a-player-with-no-energy-pays-none-for-a-card-of-mana-value-zero",
            "a-player-with-no-energy-pays-none-for-a-permanent-of-mana-value-zero",
        ],
    ),
    (
        M::XMayBeNone,
        &["107.3"],
        &[
            "a-real-land-becomes-a-creature-only-with-an-x-of-one-or-more",
            "a-real-mage-returns-a-creature-only-for-one-artifact-or-more",
            "a-real-artifact-gives-a-player-three-mana-for-each-artifact-sacrificed",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::XCountersTakesOne, "gx-core::control::activate::xcost"),
    (M::XCountersOffersNone, "gx-core::control::activate::xcost"),
    (M::AllCountersNotKept, "gx-core::control::activate::costs::counters"),
    (M::XExileTakesOne, "gx-core::control::activate::xcost"),
    (M::XRevealShowsOne, "gx-core::control::activate::xcost"),
    (M::XEnergyPaysOne, "gx-core::control::activate::xcost"),
    (M::XLifeOfAnAbilityPaysOne, "gx-core::control::activate::xcost"),
    (M::CardIsShownTwice, "gx-core::control::activate::costs::several"),
    (M::EnergyValueOfferedShort, "gx-core::exec::pay"),
    (M::NoEnergyAsksForSome, "gx-core::exec::pay"),
    (M::XMayBeNone, "gx-core::control::activate::xcost"),
];
