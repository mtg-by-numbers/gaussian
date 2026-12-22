//! `gx-scenario::run::engine::mutant::eng_discard`: the engine points for the
//! discard and cycle triggers, "whenever you discard a card", "cycles or
//! discards" and "when you cycle this card" (CR 702.29c, 702.29d). A variant
//! is a one-line wrong branch behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngDiscard;
    /// A discard row hears every card put into a graveyard, whatever moved
    /// it: a milled card triggers "whenever you discard a card".
    DiscardHearsAnyCause,
    /// A "when you cycle this card" row also hears a card discarded another
    /// way, as if every discard were a cycle (CR 702.29c).
    CycleHearsPlainDiscard,
    /// A card newly put into its owner's graveyard is never a source, so the
    /// trigger index is not rebuilt for its graveyard trigger (CR 702.29c).
    GraveyardArrivalNotASource,
    /// A cycled card's discard matches its row twice: a "cycles or discards"
    /// row triggers twice for one card (CR 702.29d).
    CycledDiscardTriggersTwice,
    /// A discard hears only a move to a graveyard: a card a replacement
    /// effect sends to exile instead is no longer a discard (CR 701.9c).
    DiscardReplacedNotHeard,
    /// A card that hears its own cycling is listed from a graveyard only:
    /// one a replacement effect exiles instead never triggers (CR 702.29c).
    OwnDiscardHeardFromGraveyardOnly,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DiscardHearsAnyCause, "discard-hears-any-cause"),
    (M::CycleHearsPlainDiscard, "cycle-hears-plain-discard"),
    (M::GraveyardArrivalNotASource, "graveyard-arrival-not-a-source"),
    (M::CycledDiscardTriggersTwice, "cycled-discard-triggers-twice"),
    (M::DiscardReplacedNotHeard, "discard-replaced-not-heard"),
    (
        M::OwnDiscardHeardFromGraveyardOnly,
        "own-discard-heard-from-graveyard-only",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DiscardHearsAnyCause,
        &["702.29d"],
        &["a-plain-discard-triggers-the-discard-watchers-once-for-each-card"],
    ),
    (
        M::CycleHearsPlainDiscard,
        &["702.29c"],
        &["cycling-this-card-triggers-only-when-it-is-cycled"],
    ),
    (
        M::GraveyardArrivalNotASource,
        &["702.29c"],
        &["cycling-this-card-triggers-only-when-it-is-cycled"],
    ),
    (
        M::CycledDiscardTriggersTwice,
        &["702.29d"],
        &["a-cycled-card-triggers-a-cycles-or-discards-watcher-once"],
    ),
    (
        M::DiscardReplacedNotHeard,
        &["701.9c"],
        &["a-discarded-card-replaced-to-exile-still-triggers-the-discard-watcher"],
    ),
    (
        M::OwnDiscardHeardFromGraveyardOnly,
        &["702.29c"],
        &[
            "a-cycled-card-a-replacement-exiles-still-triggers-its-own-cycle-ability",
            "a-real-cycled-card-a-replacement-exiles-still-triggers-its-own-cycle-ability",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DiscardHearsAnyCause, "gx-core::trigger::program"),
    (M::CycleHearsPlainDiscard, "gx-core::trigger::program"),
    (M::GraveyardArrivalNotASource, "gx-view::trig_index"),
    (M::CycledDiscardTriggersTwice, "gx-core::trigger"),
    (M::DiscardReplacedNotHeard, "gx-view::trig_index"),
    (M::OwnDiscardHeardFromGraveyardOnly, "gx-view::trig_index"),
];
