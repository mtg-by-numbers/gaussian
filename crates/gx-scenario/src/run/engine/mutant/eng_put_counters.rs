// group: EngPutCounters + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_put_counters`: engine points for a
//! replacement of the counters that would be put on a permanent (CR 122.6, 614.1a).
//! A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`, compiled in a debug build only.

group! {
    EngPutCounters;
    /// Every kind of counter is replaced, not the named one (wrong, CR 614.1a).
    AnyCounterKindReplaced,
    /// Counters a permanent enters with are not put on it (wrong, CR 122.6).
    EntryCountersMissed,
    /// The replacement applies twice to one event (wrong, CR 614.5).
    CounterChangeTwice,
    /// The experience counters a player has are read of the next player (wrong, CR 122.1).
    ExperienceOfTheNextPlayer,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AnyCounterKindReplaced, "put-counters-any-kind"),
    (M::EntryCountersMissed, "put-counters-not-on-entry"),
    (M::CounterChangeTwice, "put-counters-applied-twice"),
    (M::ExperienceOfTheNextPlayer, "experience-of-the-next-player"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AnyCounterKindReplaced,
        &["614.1a"],
        &["a-real-enchantment-puts-one-more-counter-of-its-kind-on-your-creature"],
    ),
    (
        M::EntryCountersMissed,
        &["122.6"],
        &[
            "a-real-planeswalker-enters-with-and-is-paid-one-more-loyalty-counter",
            "a-real-artifact-enters-with-one-more-charge-counter",
        ],
    ),
    (
        M::CounterChangeTwice,
        &["614.5"],
        &["a-real-doubler-doubles-the-counters-of-one-event-once"],
    ),
    (
        M::ExperienceOfTheNextPlayer,
        &["601.2f", "604.1"],
        &[
            "a-real-creature-grows-with-the-experience-counters-of-its-controller",
            "a-real-spell-costs-less-for-each-experience-counter",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AnyCounterKindReplaced, "gx-core::replace::put_counters"),
    (M::EntryCountersMissed, "gx-core::replace::put_counters"),
    (M::CounterChangeTwice, "gx-core::replace::put_counters"),
    (M::ExperienceOfTheNextPlayer, "gx-state::event"),
];
