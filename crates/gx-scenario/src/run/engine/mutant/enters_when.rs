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
];

/// No engine point here is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// The claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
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
];
