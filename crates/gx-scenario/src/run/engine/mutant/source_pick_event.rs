// group: SourcePickEvent + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::source_pick_event`: the engine points for the objects of a triggered
//! ability's event in the choice of a source of damage and in the shield it makes
//! (`gx-core::control::choose::mixed`, `gx-core::replace::source`; CR 609.7a). Each is
//! a cold wrong branch behind `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md, "Engine points"),
//! compiled in a debug build only.

group! {
    SourcePickEvent;
    /// An object of the event that has left its zone is no choice (wrong, CR 609.7a).
    SourcePickForgetsADepartedEventObject,
    /// An object that a trigger only counts is a choice (wrong, CR 609.7a).
    SourcePickOffersWhatATriggerCounts,
    /// An attacker is a choice when a trigger names only its defending player (wrong, CR 609.7a).
    SourcePickOffersWhoseDefenderIsNamed,
    /// A shield does not stop the departed object its chosen card stood for (wrong, CR 609.7a).
    ShieldForgetsWhomTheChoiceStoodFor,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::SourcePickForgetsADepartedEventObject,
        "source-pick-forgets-a-departed-event-object",
    ),
    (
        M::SourcePickOffersWhatATriggerCounts,
        "source-pick-offers-what-a-trigger-counts",
    ),
    (
        M::SourcePickOffersWhoseDefenderIsNamed,
        "source-pick-offers-whose-defender-is-named",
    ),
    (
        M::ShieldForgetsWhomTheChoiceStoodFor,
        "shield-forgets-whom-the-choice-stood-for",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SourcePickForgetsADepartedEventObject,
        &["609.7a"],
        &[
            "a-real-source-pick-offers-an-attacker-an-attack-trigger-refers-to-after-it-left",
            "a-real-source-pick-offers-a-creature-that-died-when-a-trigger-reads-its-size",
            "a-real-source-pick-offers-a-creature-that-died-when-a-trigger-returns-it",
            "a-real-source-pick-offers-a-permanent-that-dealt-damage-after-it-left",
        ],
    ),
    (
        M::SourcePickOffersWhatATriggerCounts,
        &["609.7a"],
        &["a-real-source-pick-does-not-offer-an-attacker-a-trigger-only-counts"],
    ),
    (
        M::SourcePickOffersWhoseDefenderIsNamed,
        &["609.7a"],
        &["a-real-source-pick-does-not-offer-an-attacker-when-a-trigger-names-only-the-defender"],
    ),
    (
        M::ShieldForgetsWhomTheChoiceStoodFor,
        &["609.7a"],
        &[
            "a-real-shield-prevents-damage-from-a-chosen-creature-that-had-died",
            "a-real-shield-prevents-damage-from-the-chosen-source-of-an-ability-that-had-died",
            "a-real-shield-prevents-damage-from-a-chosen-creature-that-is-back-in-hand",
            "a-real-shield-prevents-damage-from-a-chosen-creature-whose-card-has-returned-since",
            "a-real-creature-takes-the-damage-of-the-chosen-source-of-an-ability-that-had-died",
            "a-real-samurai-takes-the-damage-of-a-chosen-creature-whose-card-has-returned-since",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::SourcePickForgetsADepartedEventObject,
        "gx-core::control::choose",
    ),
    (
        M::SourcePickOffersWhatATriggerCounts,
        "gx-core::control::choose",
    ),
    (
        M::SourcePickOffersWhoseDefenderIsNamed,
        "gx-core::control::choose",
    ),
    (
        M::ShieldForgetsWhomTheChoiceStoodFor,
        "gx-core::replace",
    ),
];
