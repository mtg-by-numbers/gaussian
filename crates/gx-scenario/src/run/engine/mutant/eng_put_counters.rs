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
    /// The counters a permanent enters with by its own text are an event of their own beside those that
    /// what put it there gives it (wrong, CR 614.5).
    EntryCountersTwoEvents,
    /// The experience counters a player has are read of the next player (wrong, CR 122.1).
    ExperienceOfTheNextPlayer,
    /// A permanent that can't have counters enters with the ones it is given (wrong, CR 614.17d).
    OwnBanUnreadAsItEnters,
    /// A stun counter goes though its permanent can't become untapped (wrong, CR 122.1d, 614.17c).
    StunCounterGoesUnasked,
    /// A counter that can't be put on the second object is taken from the first (wrong, CR 122.5).
    MovedCounterGoesUnasked,
    /// Riot and tribute ask about a counter that can't be put (wrong, CR 614.17b).
    BarredEntryCounterOffered,
    /// An instruction asks about counters that can't be put (wrong, CR 608.2d, 614.17b).
    BarredCountersOffered,
    /// A kind of counter that can't be put where it goes can be picked (wrong, CR 608.2d, 614.17b).
    BarredKindsOffered,
    /// A kind of counter to move is asked for though the object it would go to is gone (wrong, CR 122.5, 608.2d).
    KindAskedForAGoneDestination,
    /// "You may move a counter" is asked though no kind of counter can move (wrong, CR 608.2d).
    MayMoveAPickedCounterAsks,
    /// "You may remove a counter" is asked though none is there (wrong, CR 608.2d).
    MayRemoveNoCounterAsks,
    /// "If an effect would put counters" hears those of a cost, a turn-based action or damage (wrong, CR 614.16).
    CountersOfNoEffectReplaced,
    /// Counters another replacement puts in place of a cost's are still no effect's (wrong, CR 614.16).
    ChangedCountersKeepNoEffect,
    /// The player who gets counters is heard as the one who puts them (wrong, CR 122.6a).
    PlayerCountersByTheirHolder,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AnyCounterKindReplaced, "put-counters-any-kind"),
    (M::EntryCountersMissed, "put-counters-not-on-entry"),
    (M::CounterChangeTwice, "put-counters-applied-twice"),
    (M::EntryCountersTwoEvents, "entry-counters-two-events"),
    (M::ExperienceOfTheNextPlayer, "experience-of-the-next-player"),
    (M::OwnBanUnreadAsItEnters, "own-counter-ban-unread-as-it-enters"),
    (M::StunCounterGoesUnasked, "stun-counter-goes-for-a-barred-untap"),
    (M::MovedCounterGoesUnasked, "moved-counter-goes-for-a-barred-put"),
    (M::BarredEntryCounterOffered, "barred-entry-counter-offered"),
    (M::BarredCountersOffered, "barred-counters-offered"),
    (M::BarredKindsOffered, "barred-kinds-offered"),
    (M::KindAskedForAGoneDestination, "kind-asked-for-a-gone-destination"),
    (M::MayMoveAPickedCounterAsks, "may-move-a-picked-counter-always-asks"),
    (M::MayRemoveNoCounterAsks, "may-remove-no-counter-asks"),
    (M::CountersOfNoEffectReplaced, "put-by-effect-hears-any"),
    (M::ChangedCountersKeepNoEffect, "changed-counters-keep-no-effect"),
    (M::PlayerCountersByTheirHolder, "player-counters-by-their-holder"),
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
        M::EntryCountersTwoEvents,
        &["614.5", "616.1f"],
        &[
            "a-real-returned-creature-with-its-own-counter-gets-one-more-once",
            "a-real-returned-creature-gets-one-more-from-each-of-two-adders",
            "a-real-returned-creature-with-a-counter-from-three-places-gets-one-more-once",
            "a-real-returned-creature-with-its-own-counter-adds-before-it-doubles",
            "a-real-returned-creature-with-its-own-counter-doubles-before-it-adds",
            "a-real-returned-copy-with-the-counter-of-its-original-gets-one-more-once",
            "a-real-creature-back-by-undying-with-its-own-counter-gets-one-more-once",
            "a-real-returned-card-with-a-counter-if-it-is-a-creature-gets-one-more-once",
            "a-real-planeswalker-returned-with-one-more-loyalty-gets-one-more-once",
            "a-real-returned-creature-with-riot-gets-one-more-once",
        ],
    ),
    (
        M::ExperienceOfTheNextPlayer,
        &["601.2f", "604.1"],
        &[
            "a-real-creature-grows-with-the-experience-counters-of-its-controller",
            "a-real-spell-costs-less-for-each-experience-counter",
        ],
    ),
    (
        M::OwnBanUnreadAsItEnters,
        &["614.17d"],
        &["a-real-creature-that-cant-have-counters-enters-without-them"],
    ),
    (
        M::StunCounterGoesUnasked,
        &["614.17c"],
        &["a-real-stun-counter-stays-where-its-creature-cant-become-untapped"],
    ),
    (
        M::MovedCounterGoesUnasked,
        &["122.5"],
        &["a-real-counter-that-cant-be-put-is-not-moved"],
    ),
    (
        M::BarredEntryCounterOffered,
        &["614.17b"],
        &["a-real-riot-creature-that-cant-have-a-counter-has-haste", "a-real-tribute-that-cant-be-put-is-not-paid"],
    ),
    (
        M::BarredCountersOffered,
        &["614.17b"],
        &[
            "a-real-fabricate-creature-that-cant-have-counters-makes-tokens",
            "a-real-counter-that-cant-be-put-again-changes-nothing",
            "a-real-counter-that-no-creature-can-take-is-not-offered-that-turn",
        ],
    ),
    (
        M::BarredKindsOffered,
        &["614.17b"],
        &["a-real-kind-of-counter-that-cant-be-put-is-not-picked"],
    ),
    (
        M::KindAskedForAGoneDestination,
        &["122.5"],
        &[
            "a-real-picked-counter-does-not-move-when-the-second-creature-left",
            "a-real-counter-to-move-is-asked-for-only-while-both-creatures-are-there",
        ],
    ),
    (
        M::MayMoveAPickedCounterAsks,
        &["122.5"],
        &["a-real-may-move-a-counter-is-asked-only-while-one-can-move"],
    ),
    (
        M::MayRemoveNoCounterAsks,
        &["101.3"],
        &[
            "a-real-may-remove-a-counter-is-asked-only-while-one-is-there",
            "a-real-may-remove-a-counter-of-one-kind-is-asked-only-while-one-is-there",
        ],
    ),
    (
        M::CountersOfNoEffectReplaced,
        &["614.1a"],
        &[
            "a-real-enchantment-doubles-the-counters-an-effect-puts-and-not-those-of-a-cost",
            "a-real-enchantment-does-not-double-the-counters-of-wither-damage",
            "a-real-enchantment-does-not-double-the-lore-counter-of-a-turn",
            "a-real-enchantment-doubles-counters-of-an-effect-and-not-of-infect-damage",
        ],
    ),
    (
        M::ChangedCountersKeepNoEffect,
        &["614.1a"],
        &["a-real-cost-changed-by-another-effect-is-doubled-as-an-effect"],
    ),
    (
        M::PlayerCountersByTheirHolder,
        &["122.6a"],
        &[
            "a-real-creature-doubles-what-its-player-puts-and-halves-what-opponents-put",
            "a-real-creature-adds-one-to-the-counters-its-player-puts-on-themself",
            "a-real-creature-doubles-the-poison-its-players-toxic-creature-gives",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AnyCounterKindReplaced, "gx-core::replace::put_counters"),
    (M::EntryCountersMissed, "gx-core::replace::put_counters"),
    (M::CounterChangeTwice, "gx-core::replace::put_counters"),
    (M::EntryCountersTwoEvents, "gx-core::act::entering"),
    (M::ExperienceOfTheNextPlayer, "gx-state::event"),
    (M::OwnBanUnreadAsItEnters, "gx-core::replace::entering"),
    (M::StunCounterGoesUnasked, "gx-core::stun"),
    (M::MovedCounterGoesUnasked, "gx-core::exec::counters"),
    (M::BarredEntryCounterOffered, "gx-core::control::replace"),
    (M::BarredCountersOffered, "gx-core::exec::choice"),
    (M::BarredKindsOffered, "gx-core::exec::choice"),
    (M::KindAskedForAGoneDestination, "gx-core::exec::choice"),
    (M::MayMoveAPickedCounterAsks, "gx-core::exec::counters"),
    (M::MayRemoveNoCounterAsks, "gx-core::exec::counters"),
    (M::CountersOfNoEffectReplaced, "gx-core::replace::put_counters"),
    (M::ChangedCountersKeepNoEffect, "gx-core::replace::put_counters"),
    (M::PlayerCountersByTheirHolder, "gx-core::replace::filters"),
];
