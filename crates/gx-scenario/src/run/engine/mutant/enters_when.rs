// group: EntersWhen + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::enters_when`: the engine points for "if it's a creature, it enters with
//! a +1/+1 counter on it", said by the effect that puts the permanent onto the battlefield
//! (`gx-core::act::entering::when`; CR 614.1c, 614.12, 616.1c). Each variant is a one-line wrong branch in
//! `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for each engine
//! call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EntersWhen;
    /// What the put says of a permanent of one kind is on every permanent (wrong, CR 614.1c).
    EntersWhenAlways,
    /// The permanent is read as its card is printed, without the effects on the battlefield (wrong, CR 614.12).
    EntersWhenReadsPrinted,
    /// The permanent is read before its controller has chosen what it is a copy of (wrong, CR 616.1c).
    EntersWhenBeforeTheCopy,
    /// The haste of riot, or a keyword a permanent entered with, is an ability it can have lost before
    /// (wrong, CR 613.7, 614.1c).
    RiotHasteIsAnAbility,
    /// A dashed creature that becomes a copy of another keeps the haste (wrong, CR 702.109a, 707.2).
    DashHasteOutlivesTheCopy,
    /// The haste of a dashed creature is an effect that no loss of abilities takes (wrong, CR 702.109a).
    DashHasteIsNoAbility,
    /// A permanent enters with a counter of every kind its controller could choose (wrong, CR 614.12a).
    CounterChoiceKeepsAll,
    /// "That wasn't cast" is not looked at: what was cast is exiled too (wrong, CR 614.1a).
    UncastUnread,
    /// A token is one of the cards that weren't cast (wrong, CR 608.3f).
    UncastCardAnyObject,
    /// What is said of a creature's entering for a turn brings it no counter (wrong, CR 614.1c).
    EntersWithMoreDropped,
    /// A permanent that enters under an opponent's control stays with the player who chose (wrong, CR 616.1b).
    EntersUnderChooser,
    /// What else replaces the entry still reads the player who chose (wrong, CR 614.12).
    EntersUnderReadLate,
    /// The player who chooses an opponent may name themselves (wrong, CR 102.3).
    EntersUnderAnyone,
    /// A permanent enters with a counter for each object, not for each counter on them (wrong, CR 122.1).
    EntersCountsTheObjects,
    /// A creature whose spell gained bloodthirst has the counters whatever was dealt damage (wrong, CR 702.54a).
    GivenBloodthirstAlways,
    /// The second entry choice on an `Entry::choose: [u8; 2]` permanent is dropped (wrong, CR 614.1c, 614.12).
    SecondEnterChoiceDropped,
    /// The second entry choice's `except_also` restriction is ignored and `except` is read instead (wrong, CR 102.3, 614.12).
    SecondEnterExceptIgnored,
    /// A restricted colour-list entry choice ("choose black or red") offers all five colours (wrong, CR 105.1, 614.1c).
    EnterColourListOffersAll,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EntersWhenAlways, "enters-when-always"),
    (M::EntersWhenReadsPrinted, "enters-when-reads-printed"),
    (M::EntersWhenBeforeTheCopy, "enters-when-before-the-copy"),
    (M::RiotHasteIsAnAbility, "riot-haste-is-an-ability"),
    (M::DashHasteOutlivesTheCopy, "dash-haste-outlives-the-copy"),
    (M::DashHasteIsNoAbility, "dash-haste-is-no-ability"),
    (M::CounterChoiceKeepsAll, "counter-choice-keeps-all"),
    (M::UncastUnread, "uncast-unread"),
    (M::UncastCardAnyObject, "uncast-card-any-object"),
    (M::EntersWithMoreDropped, "enters-with-more-dropped"),
    (M::EntersUnderChooser, "enters-under-chooser"),
    (M::EntersUnderReadLate, "enters-under-read-late"),
    (M::EntersUnderAnyone, "enters-under-anyone"),
    (M::EntersCountsTheObjects, "enter-counted-counters-is-count"),
    (M::GivenBloodthirstAlways, "given-bloodthirst-unconditional"),
    (M::SecondEnterChoiceDropped, "second-enter-choice-dropped"),
    (M::SecondEnterExceptIgnored, "second-enter-except-ignored"),
    (M::EnterColourListOffersAll, "enter-colour-list-offers-all"),
];

/// No engine point here is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// The claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::GivenBloodthirstAlways,
        &["702.54a"],
        &["a-real-spell-that-gained-bloodthirst-asks-for-the-damage-as-its-creature-enters"],
    ),
    (
        M::EntersWhenAlways,
        &["614.12"],
        &[
            "a-returned-artifact-that-a-static-makes-a-creature-enters-with-the-counter",
            "a-returned-god-that-enters-as-no-creature-gets-no-counter",
            "a-counter-doubler-doubles-the-counter-a-returned-creature-enters-with",
            "a-legendary-creature-returned-by-a-mode-gets-two-counters-and-an-artifact-none",
            "an-attacking-hero-returns-heroes-with-a-counter-and-others-without",
            "each-land-an-effect-returns-enters-tapped-and-the-others-untapped",
            "each-of-the-permanents-returned-at-once-gets-its-own-counter",
            "a-returned-creature-that-enters-as-a-copy-of-an-artifact-gets-no-counter",
            "an-effect-puts-a-creature-with-x-in-its-cost-down-with-a-counter-for-each-land",
            "a-creature-or-spacecraft-put-down-enters-with-its-own-kind-of-counter",
        ],
    ),
    (
        M::EntersWhenReadsPrinted,
        &["614.12"],
        &[
            "a-returned-artifact-that-a-static-makes-a-creature-enters-with-the-counter",
            "a-returned-god-that-enters-as-no-creature-gets-no-counter",
            "a-returned-god-without-devotion-is-not-a-zombie-when-devotion-rises",
        ],
    ),
    (
        M::EntersWhenBeforeTheCopy,
        &["616.1c"],
        &[
            "a-returned-artifact-that-enters-as-a-copy-of-a-creature-gets-the-counter",
            "a-returned-creature-that-enters-as-a-copy-of-an-artifact-gets-no-counter",
        ],
    ),
    (
        M::RiotHasteIsAnAbility,
        &["614.1c", "702.136a"],
        &[
            "an-older-loss-of-all-abilities-leaves-the-keyword-it-entered-with",
            "an-older-loss-of-all-abilities-leaves-the-haste-of-riot",
        ],
    ),
    (
        M::CounterChoiceKeepsAll,
        &["614.12a"],
        &[
            "a-creature-enters-with-the-kind-of-counter-its-controller-chooses",
            "a-creature-enters-with-two-of-three-kinds-of-counter",
            "a-counter-doubler-doubles-the-kind-that-was-chosen",
            "a-copy-of-a-creature-with-a-choice-of-counters-chooses-its-own",
            "an-escaped-creature-enters-with-the-counter-chosen-and-a-cast-one-with-none",
            "a-creature-copies-the-chosen-counters-of-the-one-that-came-before",
            "two-players-choose-their-counters-in-turn-order",
        ],
    ),
    (
        M::DashHasteOutlivesTheCopy,
        &["702.109a", "702.152a"],
        &[
            "a-dashed-creature-that-becomes-a-copy-has-no-haste",
            "a-blitzed-creature-that-becomes-a-copy-has-no-haste",
        ],
    ),
    (
        M::DashHasteIsNoAbility,
        &["702.109a"],
        &["a-dashed-creature-that-loses-all-abilities-has-no-haste"],
    ),
    (
        M::UncastUnread,
        &["614.1a", "614.6"],
        &[
            "a-creature-that-was-not-cast-is-exiled-instead-of-entering",
            "creature-tokens-that-would-enter-are-not-created-where-what-was-not-cast-is-exiled",
            "a-sacrificed-creature-says-what-was-not-cast-is-exiled-this-turn",
        ],
    ),
    (
        M::UncastCardAnyObject,
        &["608.3f"],
        &["a-token-enters-where-cards-that-were-not-cast-are-exiled"],
    ),
    (
        M::EntersWithMoreDropped,
        &["614.1c"],
        &[
            "creatures-enter-with-one-more-counter-for-each-time-an-effect-said-so-this-turn",
            "a-counter-doubler-doubles-the-counter-a-creature-enters-with-this-turn",
        ],
    ),
    (
        M::EntersUnderChooser,
        &["616.1b"],
        &[
            "a-creature-enters-under-the-control-of-the-opponent-its-caster-chose",
            "a-token-copy-enters-under-the-control-of-the-opponent-its-maker-chose",
            "a-copy-of-a-creature-that-enters-under-an-opponent-asks-after-the-copy",
        ],
    ),
    (
        M::EntersUnderReadLate,
        &["614.12"],
        &[
            "a-creature-that-enters-under-an-opponent-meets-the-effects-on-that-players-creatures",
            "a-creature-that-enters-under-an-opponent-is-no-creature-of-its-casters-to-that-player",
        ],
    ),
    (
        M::EntersUnderAnyone,
        &["616.1b"],
        &["a-creature-enters-under-the-control-of-the-opponent-its-caster-chose"],
    ),
    (
        M::EntersCountsTheObjects,
        &["122.6"],
        &["a-creature-enters-with-a-counter-for-each-counter-on-its-controllers-others"],
    ),
    (
        M::SecondEnterChoiceDropped,
        &["614.12"],
        &["a-real-dual-enter-choice-pumps-white-and-sacrifices-when-chosen-player-leaves"],
    ),
    (
        M::SecondEnterExceptIgnored,
        &["614.12"],
        &["a-real-dual-enter-choice-pumps-white-and-sacrifices-when-chosen-player-leaves"],
    ),
    (
        M::EnterColourListOffersAll,
        &["614.1c"],
        &["a-real-colour-list-enter-choice-offers-only-black-or-red-and-retaliates"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EntersWhenAlways, "gx-core::act::entering::when"),
    (M::EntersWhenReadsPrinted, "gx-core::act::entering::when"),
    (M::EntersWhenBeforeTheCopy, "gx-core::act::entering::when"),
    (M::RiotHasteIsAnAbility, "gx-view::chars::scope"),
    (M::DashHasteOutlivesTheCopy, "gx-view::ce::riot"),
    (M::DashHasteIsNoAbility, "gx-view::chars::scope"),
    (M::CounterChoiceKeepsAll, "gx-core::control::replace::entry::counters"),
    (M::UncastUnread, "gx-core::replace::qual"),
    (M::UncastCardAnyObject, "gx-core::replace::qual"),
    (M::EntersWithMoreDropped, "gx-core::replace::zone_redirect"),
    (M::EntersUnderChooser, "gx-core::act::entering::under"),
    (M::EntersUnderReadLate, "gx-core::act::entering::grant"),
    (M::EntersUnderAnyone, "gx-core::act::entering::under"),
    (M::EntersCountsTheObjects, "gx-core::act::entering"),
    (M::GivenBloodthirstAlways, "gx-core::act::entering::spell_fact"),
    (M::SecondEnterChoiceDropped, "gx-core::act::entering::asks"),
    (M::SecondEnterExceptIgnored, "gx-core::control::replace::entry"),
    (M::EnterColourListOffersAll, "gx-core::control::choose::chosen"),
];
