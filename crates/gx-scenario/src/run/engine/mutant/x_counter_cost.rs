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
    /// An X that can't be 0 may be 0 (CR 107.3a).
    XMayBeNone,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::XCountersTakesOne, "x-counters-takes-one"),
    (M::XCountersOffersNone, "x-counters-offers-none"),
    (M::AllCountersNotKept, "all-counters-not-kept"),
    (M::XExileTakesOne, "x-exile-takes-one"),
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
        M::XMayBeNone,
        &["107.3"],
        &[
            "a-real-land-becomes-a-creature-only-with-an-x-of-one-or-more",
            "a-real-mage-returns-a-creature-only-for-one-artifact-or-more",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::XCountersTakesOne, "gx-core::control::activate::xcost"),
    (M::XCountersOffersNone, "gx-core::control::activate::xcost"),
    (M::AllCountersNotKept, "gx-core::control::activate::costs::counters"),
    (M::XExileTakesOne, "gx-core::control::activate::xcost"),
    (M::XMayBeNone, "gx-core::control::activate::xcost"),
];
