// group: CrCompileKeywordAct + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_compile_keyword_act`: the wrong
//! compiles and engine points of the keyword actions of `KeywordAct` (CR 500.7,
//! 701.30b, 701.37a, 701.50b, 701.50f, 702.26a), each a `toggle::on("name")` branch in
//! `gx-compile` ([`toggle`]) or an engine point in `gx-core` ([`POINTS`]).

group! {
    CrCompileKeywordAct;
    /// An extra turn goes to the ability's controller, whoever the card
    /// names as the player who takes it (wrong, CR 500.7).
    ExtraTurnForController,
    /// Monstrosity puts its counters even on a permanent that is monstrous
    /// already (wrong, CR 701.37a).
    MonstrosityRepeats,
    /// What made a permanent monstrous does not say its X: another ability reads 0 (wrong, CR 701.37c).
    MonstrousXForgotten,
    /// A phase-out is done one at a time: only the first chosen target phases
    /// out and the others stay (wrong, CR 702.26a).
    PhaseOutOneByOne,
    /// It becomes night is compiled as it becomes day (wrong, CR 732.1).
    BecomeNightIsDay,
    /// "If it's night" is tested as "if it's day" (wrong, CR 732.1).
    NightReadsAsDay,
    /// A becomes-monstrous trigger never matches its designation event
    /// (wrong, CR 701.37a).
    BecomesMonstrousDropped,
    /// A completed connive emits no connive event, so connive triggers never
    /// fire (wrong, CR 701.50f).
    ConniveNoEvent,
    /// A connive of 0 is a connive: its triggers fire (wrong, CR 701.50e).
    ConniveZeroConnives,
    /// A connive trigger requires the conniving permanent to still be on the
    /// battlefield, ignoring last known information (wrong, CR 701.50b).
    ConniveTriggerNeedsLivePermanent,
    /// Airbend only exiles the permanent: its owner gets no permission to
    /// cast it (wrong, CR 701.65a).
    AirbendOnlyExiles,
    /// Airbending several targets exiles only the first (wrong, CR 701.65a,
    /// 608.2f).
    AirbendFirstTargetOnly,
    UpToOneOfTwoKindsIsOne,
    WordExileLinkedInBatch,
    FaceUpXIsOne,
    /// A fight emits no fight event, so fight triggers never fire (wrong,
    /// CR 701.14a).
    FightNotAnAct,
    /// Every seat reveals and may bottom in a clash, not only the controller
    /// and the opponent they chose (wrong, CR 701.30b).
    ClashEveryPlayer,
    /// A player who reveals no card in a clash counts as one who revealed a
    /// card of mana value 0 (wrong, CR 701.30d).
    ClashNoCardIsZero,
    /// What is done when the clash is not won is done after a win too (wrong, CR 701.30d).
    ClashOtherwiseIsAlso,
    /// What is done to the player clashed with is done to the controller (wrong, CR 701.30b).
    ClashOtherIsTheController,
    /// A one-shot skip hits the ability's controller instead of the named
    /// player (wrong, CR 500.11, 614.10).
    SkipNextHitsController,
    /// Stacked skips in one routine collapse to a single skip instead of
    /// skipping each occurrence (wrong, CR 500.11).
    SkipNextCollapsesStack,
    /// A one-shot skip emits the upkeep step bit instead of the named turn,
    /// phase or step (wrong, CR 500.11).
    SkipNextWrongPart,
    /// A saddle ability resolves and marks nothing (wrong, CR 702.171b).
    MountStaysUnsaddled,
    /// A saddle ability may be activated at any time (wrong, CR 702.171a).
    SaddledAtAnyTime,
    /// A creature's crewing bonus counts to saddle (wrong, CR 702.171a).
    CrewBonusSaddles,
    /// Any cost that taps a total power is crew's (wrong, CR 702.122a, 702.122b).
    PowerTapIsCrew,
    /// An ability that harnesses its source marks nothing (wrong, CR 701.64a).
    HarnessMarksNothing,
    /// A permanent has the ability that it has only while it is harnessed all the time (wrong, CR 702.186b).
    HarnessedAbilityAlways,
    /// A harnessed permanent is harnessed no more when the turn ends (wrong, CR 701.64b).
    HarnessedForATurn,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ExtraTurnForController,
        &["500.7"],
        &["a-real-extra-turn-spell-gives-its-target-player-the-next-turn"],
    ),
    (
        M::MonstrosityRepeats,
        &["701.37a"],
        &[
            "a-real-monstrosity-puts-its-counters-once",
            "a-real-becomes-monstrous-trigger-fires-once",
        ],
    ),
    (
        M::MonstrousXForgotten,
        &["701.37c"],
        &[
            "a-real-creature-made-monstrous-for-x-names-that-many-targets",
            "a-real-creature-that-is-gone-still-knows-the-x-that-made-it-monstrous",
            "a-real-creature-made-monstrous-for-x-makes-that-many-tokens-of-that-size",
        ],
    ),
    (
        M::PhaseOutOneByOne,
        &["702.26a"],
        &["a-real-phase-out-spell-phases-out-each-target-together"],
    ),
    (
        M::BecomeNightIsDay,
        &["732.1"],
        &["a-real-night-spell-hears-the-day-night-trigger"],
    ),
    (
        M::NightReadsAsDay,
        &["732.1"],
        &["a-real-night-condition-shrinks-a-creature-more"],
    ),
    (
        M::BecomesMonstrousDropped,
        &["701.37a"],
        &["a-real-becomes-monstrous-trigger-fires-once"],
    ),
    (
        M::ConniveNoEvent,
        &["701.50f"],
        &["a-real-connive-trigger-fires-for-live-and-gone-creatures"],
    ),
    (
        M::ConniveZeroConnives,
        &["701.50e"],
        &["a-real-connive-of-zero-is-no-connive"],
    ),
    (
        M::ConniveTriggerNeedsLivePermanent,
        &["701.50b"],
        &["a-real-connive-trigger-fires-for-live-and-gone-creatures"],
    ),
    (
        M::AirbendOnlyExiles,
        &["701.65a"],
        &["a-real-airbend-exiles-a-creature-its-owner-casts-for-two"],
    ),
    (
        M::AirbendFirstTargetOnly,
        &["701.65a"],
        &["a-real-airbend-up-to-two-targets-are-both-castable-for-two"],
    ),
    (
        M::UpToOneOfTwoKindsIsOne,
        &["115.6"],
        &["a-real-airbend-of-up-to-one-creature-or-spell-may-choose-none"],
    ),
    (
        M::WordExileLinkedInBatch,
        &["607.2a"],
        &[
            "a-real-turned-up-creature-exiles-x-of-two-zones-and-returns-them-as-it-leaves",
            "a-real-two-turned-up-creatures-each-return-their-own-cards-and-a-dead-target-is-not-exiled",
            "a-real-turned-up-creature-exiles-ten-of-two-zones-and-returns-all-ten",
        ],
    ),
    (
        M::FaceUpXIsOne,
        &["702.168e"],
        &[
            "a-real-turned-up-creature-exiles-x-of-two-zones-and-returns-them-as-it-leaves",
            "a-real-turned-up-creature-exiles-ten-of-two-zones-and-returns-all-ten",
            "a-real-turned-up-creature-with-x-of-zero-exiles-nothing-and-returns-nothing",
        ],
    ),
    (
        M::FaceUpXIsOne,
        &["702.37e"],
        &["a-real-morph-cost-with-x-gives-its-x-to-the-turned-face-up-ability"],
    ),
    (
        M::FightNotAnAct,
        &["701.14a"],
        &["a-real-fight-trigger-counters-the-fighter-at-the-next-end-step"],
    ),
    (
        M::ClashEveryPlayer,
        &["701.30b"],
        &["a-real-clash-is-with-one-chosen-opponent-and-the-win-runs-its-step"],
    ),
    (
        M::ClashNoCardIsZero,
        &["701.30d"],
        &[
            "a-real-clash-is-won-by-a-revealed-land-when-the-opponent-has-no-library",
            "a-real-clash-counts-only-the-cards-revealed-in-it",
        ],
    ),
    (
        M::ClashOtherwiseIsAlso,
        &["701.30d"],
        &["a-real-clash-won-makes-the-target-discard-two-and-no-third"],
    ),
    (
        M::ClashOtherIsTheController,
        &["701.30b"],
        &["a-real-clash-won-keeps-the-creatures-of-the-other-player-tapped"],
    ),
    (
        M::SkipNextHitsController,
        &["500.11"],
        &[
            "a-real-spell-skips-target-players-next-draw-step",
            "a-real-creature-skips-target-opponents-next-combat-phase",
        ],
    ),
    (
        M::SkipNextCollapsesStack,
        &["500.11"],
        &["a-real-artifact-creature-skips-controllers-next-two-turns"],
    ),
    (
        M::SkipNextWrongPart,
        &["500.11"],
        &[
            "a-real-spell-skips-target-players-next-draw-step",
            "a-real-creature-skips-target-opponents-next-combat-phase",
            "a-real-artifact-creature-skips-controllers-next-two-turns",
            "a-real-creature-ability-skips-controllers-next-untap-step",
        ],
    ),
    (
        M::MountStaysUnsaddled,
        &["702.171b"],
        &[
            "a-real-mount-saddled-triggers-as-it-attacks-that-turn-only",
            "a-real-artifact-saddles-a-target-mount",
            "a-real-mount-that-enters-is-saddled-by-another-card",
        ],
    ),
    (
        M::SaddledAtAnyTime,
        &["702.171a"],
        &["a-real-saddle-ability-is-offered-only-at-sorcery-timing"],
    ),
    (
        M::CrewBonusSaddles,
        &["702.171a"],
        &[
            "a-real-crewing-bonus-does-not-count-to-saddle",
            "a-real-creature-crews-with-its-toughness-and-saddles-with-its-power",
        ],
    ),
    (
        M::PowerTapIsCrew,
        &["702.122b"],
        &["a-real-cost-of-total-power-that-is-not-crew-takes-no-crewing-bonus"],
    ),
    (
        M::HarnessMarksNothing,
        &["701.64a"],
        &[
            "a-real-harnessed-artifact-exiles-and-returns-a-permanent-at-each-of-its-end-steps",
            "a-real-artifact-harnessed-in-the-upkeep-itself-returns-a-creature-from-the-next-one",
        ],
    ),
    (
        M::HarnessMarksNothing,
        &["702.186b"],
        &["a-real-harnessed-artifact-under-another-players-control-works-in-that-players-end-step"],
    ),
    (
        M::HarnessedAbilityAlways,
        &["702.186b"],
        &[
            "a-real-harnessed-artifact-exiles-and-returns-a-permanent-at-each-of-its-end-steps",
            "a-real-artifact-harnessed-in-the-upkeep-itself-returns-a-creature-from-the-next-one",
            "a-real-harnessed-designation-is-not-copied-and-ends-as-the-artifact-leaves",
            "a-real-artifact-that-left-before-its-harness-ability-resolves-is-not-harnessed",
        ],
    ),
    (
        M::HarnessedForATurn,
        &["701.64b"],
        &[
            "a-real-harnessed-artifact-exiles-and-returns-a-permanent-at-each-of-its-end-steps",
            "a-real-harnessed-artifact-that-loses-all-abilities-for-a-turn-is-harnessed-still",
        ],
    ),
];

/// The module each wrong compile or engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::ExtraTurnForController,
        "gx-compile::routine::keyword_act",
    ),
    (M::MonstrosityRepeats, "gx-compile::routine::keyword_act"),
    (M::MonstrousXForgotten, "gx-compile::routine::keyword_act"),
    (M::PhaseOutOneByOne, "gx-compile::routine::keyword_act"),
    (M::BecomeNightIsDay, "gx-compile::routine::keyword_act"),
    (M::NightReadsAsDay, "gx-compile::routine::keyword_act"),
    (
        M::UpToOneOfTwoKindsIsOne,
        "gx-front::lower::lanes::m1p_implied",
    ),
    (M::WordExileLinkedInBatch, "gx-compile::routine::word"),
    (M::FaceUpXIsOne, "gx-front::lower::lanes::m1_t4_read"),
    (
        M::BecomesMonstrousDropped,
        "gx-core::trigger::program::keyword",
    ),
    (M::ConniveNoEvent, "gx-compile::routine::keyword_act"),
    (M::ConniveZeroConnives, "gx-compile::routine::keyword_act"),
    (
        M::ConniveTriggerNeedsLivePermanent,
        "gx-core::trigger::program::keyword",
    ),
    (M::AirbendOnlyExiles, "gx-compile::routine::keyword_act"),
    (
        M::AirbendFirstTargetOnly,
        "gx-compile::routine::keyword_act",
    ),
    (M::FightNotAnAct, "gx-core::exec::damage::fight"),
    (M::ClashEveryPlayer, "gx-compile::routine::clash"),
    (M::ClashNoCardIsZero, "gx-compile::routine::clash"),
    (M::ClashOtherwiseIsAlso, "gx-compile::routine::clash"),
    (M::ClashOtherIsTheController, "gx-compile::routine::clash"),
    (M::SkipNextHitsController, "gx-compile::routine::keyword_act"),
    (M::SkipNextCollapsesStack, "gx-compile::routine::keyword_act"),
    (M::SkipNextWrongPart, "gx-compile::routine::keyword_act"),
    (M::MountStaysUnsaddled, "gx-compile::routine::keyword_act"),
    (M::SaddledAtAnyTime, "gx-front::lower::ability::tapcost"),
    (M::CrewBonusSaddles, "gx-compile::layout::parts::legs"),
    (M::PowerTapIsCrew, "gx-compile::layout::parts::legs"),
    (M::HarnessMarksNothing, "gx-compile::routine::keyword_act"),
    (M::HarnessedAbilityAlways, "gx-front::lower::statics"),
    (M::HarnessedForATurn, "gx-core::facts"),
];

/// The `gx_state::mutant::on` names the engine points turn on.
pub const POINTS: &[(M, &str)] = &[
    (M::BecomesMonstrousDropped, "becomes-monstrous-dropped"),
    (M::HarnessedForATurn, "harnessed-ends-with-the-turn"),
    (
        M::ConniveTriggerNeedsLivePermanent,
        "connive-trigger-needs-live-permanent",
    ),
    (M::FightNotAnAct, "fight-not-an-act"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle` (`None`: point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::ExtraTurnForController => Some("extra-turn-for-controller"),
        M::MonstrosityRepeats => Some("monstrosity-repeats"),
        M::MonstrousXForgotten => Some("monstrous-x-forgotten"),
        M::PhaseOutOneByOne => Some("phase-out-one-by-one"),
        M::BecomeNightIsDay => Some("become-night-is-day"),
        M::NightReadsAsDay => Some("night-reads-as-day"),
        M::ConniveNoEvent => Some("connive-no-event"),
        M::ConniveZeroConnives => Some("connive-zero-connives"),
        M::BecomesMonstrousDropped
        | M::ConniveTriggerNeedsLivePermanent
        | M::FightNotAnAct
        | M::HarnessedForATurn => None,
        M::AirbendOnlyExiles => Some("airbend-only-exiles"),
        M::AirbendFirstTargetOnly => Some("airbend-first-target-only"),
        M::UpToOneOfTwoKindsIsOne => Some("up-to-one-of-two-kinds-is-one"),
        M::WordExileLinkedInBatch => Some("word-exile-linked-in-batch"),
        M::FaceUpXIsOne => Some("face-up-x-is-one"),
        M::ClashEveryPlayer => Some("clash-every-player"),
        M::ClashNoCardIsZero => Some("clash-no-card-is-zero"),
        M::ClashOtherwiseIsAlso => Some("clash-otherwise-is-also"),
        M::ClashOtherIsTheController => Some("clash-other-is-the-controller"),
        M::SkipNextHitsController => Some("skip-next-hits-controller"),
        M::SkipNextCollapsesStack => Some("skip-next-collapses-stack"),
        M::SkipNextWrongPart => Some("skip-next-wrong-part"),
        M::MountStaysUnsaddled => Some("saddle-undesignated"),
        M::SaddledAtAnyTime => Some("saddle-any-time"),
        M::CrewBonusSaddles => Some("saddle-takes-crew-bonus"),
        M::PowerTapIsCrew => Some("power-tap-is-crew"),
        M::HarnessMarksNothing => Some("harness-undesignated"),
        M::HarnessedAbilityAlways => Some("source-test-of-a-trigger-dropped"),
    }
}
