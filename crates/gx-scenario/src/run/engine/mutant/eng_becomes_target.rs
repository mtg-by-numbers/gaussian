//! `gx-scenario::run::engine::mutant::eng_becomes_target`: the engine points for
//! "whenever a permanent becomes the target of a spell or ability" (CR 603.2,
//! 603.2c). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngBecomesTarget;
    /// A becomes-a-target row hears a spell or ability of any controller: the
    /// row's seat relation is not tested (CR 603.2).
    BecomesTargetSeatIgnored,
    /// Only the first object a spell or ability targets is heard, not each
    /// (CR 603.2).
    BecomesTargetFirstOnly,
    /// Of a spell or ability with more than 32 targets only the first 32 are heard (CR 601.2c).
    BecomesTargetHearsThirtyTwo,
    /// A becomes-a-target row hears an object in any zone, not only a
    /// permanent on the battlefield (CR 109.2, 603.2).
    TargetHeardInAnyZone,
    /// A row about a spell that becomes a target hears nothing, as a spell is no permanent (CR 112.1, 603.2).
    TargetedSpellUnheard,
    /// The targets of a spell or activated ability are heard once every cost is paid, so what a cost took
    /// away hears nothing (CR 601.2c, 602.2b, 603.2, 702.21a).
    TargetsAskedAfterCosts,
    /// "Those creatures" of "whenever you cast a spell that targets one or more creatures" is the spell
    /// itself (CR 603.2, 608.2c).
    CastGroupIsTheSpell,
    /// Of the same ability only the first target is one of "those creatures" (CR 608.2c).
    CastGroupFirstTargetOnly,
    /// A row about "a spell" hears an ability too: what targets is not asked (CR 603.2).
    BecomesTargetOfAnything,
    /// "Whenever you become the target" asks who targets, not who is targeted (CR 603.2 broken).
    PlayerTargetAsksTheCaster,
    /// "Whenever you become the target" is heard by the first player, whoever is targeted (CR 603.2 broken).
    PlayerTargetIsTheFirstPlayer,
    /// What a permanent was a target of this turn is not remembered, so each time is the first (CR 603.2).
    TargetedTurnNotWritten,
    /// That a permanent became tapped this turn is not remembered, so each time is the first (CR 603.2).
    TappedTurnNotWritten,
    /// Anything noted on a permanent this turn counts as "became tapped" (CR 603.2).
    TappedTurnReadsAnyMark,
    /// That counters were put on a permanent this turn is not remembered, so each time is the first (CR 603.2).
    FirstCounterNotWritten,
    /// A counter of any kind put on a permanent counts as a +1/+1 counter and a charge counter (CR 122.1).
    FirstCounterOfAnyKind,
    /// "Leaves the battlefield without dying" hears a permanent that dies too (CR 700.4 broken).
    LeaveAliveHearsADeath,
    /// "That spell or ability" is whatever stands next on the stack as the trigger resolves, not what
    /// made the permanent a target (CR 603.2, 608.2h).
    EventOtherIsNextOnTheStack,
    /// "Whenever you activate a loyalty ability" hears any activated ability (CR 606.1 broken).
    LoyaltyHearsAnyAbility,
    /// The loyalty counters that an activation put on count as removed (CR 606.4).
    LoyaltyPutCountsAsTaken,
    /// The source of an activated ability is nothing once it was paid as a cost (CR 113.7a broken).
    ActivatedForgetsItsSource,
    /// "An ability that targets a creature or player" hears no target player (CR 115.1 broken).
    ActivatedAimsAtObjectsAlone,
    /// An Equipment hears an ability whose cost took the creature it was attached to (CR 602.2b, 603.2 broken).
    ActivatedFindsAHostThatLeft,
    /// Nothing is known of an event's other object once it left (CR 608.2h broken).
    GoneEventOtherUnknown,
    /// "When you do" forgets the object of the first event once it left (CR 608.2h broken).
    ReflexiveForgetsWhatLeft,
    /// A source of damage that was gone as it dealt it is the card it became (CR 608.2h broken).
    GoneDamageSourceIsTheCard,
    /// The card that a source of damage became before it dealt the damage is moved as "that permanent" (wrong, CR 400.7).
    GoneSourceIsFound,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::BecomesTargetSeatIgnored, "becomes-target-seat-ignored"),
    (M::BecomesTargetFirstOnly, "becomes-target-first-only"),
    (
        M::BecomesTargetHearsThirtyTwo,
        "becomes-target-hears-thirty-two",
    ),
    (M::TargetHeardInAnyZone, "becomes-target-any-zone"),
    (M::TargetedSpellUnheard, "becomes-target-spell-unheard"),
    (M::TargetsAskedAfterCosts, "becomes-target-after-the-costs"),
    (M::CastGroupIsTheSpell, "cast-group-is-the-spell"),
    (M::CastGroupFirstTargetOnly, "cast-group-first-target-only"),
    (M::BecomesTargetOfAnything, "becomes-target-of-anything"),
    (M::PlayerTargetAsksTheCaster, "player-target-asks-the-caster"),
    (
        M::PlayerTargetIsTheFirstPlayer,
        "player-target-is-the-first-player",
    ),
    (M::TargetedTurnNotWritten, "targeted-turn-not-written"),
    (M::TappedTurnNotWritten, "tapped-turn-not-written"),
    (M::TappedTurnReadsAnyMark, "tapped-turn-reads-any-mark"),
    (M::FirstCounterNotWritten, "first-counter-not-written"),
    (M::FirstCounterOfAnyKind, "first-counter-of-any-kind"),
    (M::LeaveAliveHearsADeath, "leave-alive-hears-a-death"),
    (
        M::EventOtherIsNextOnTheStack,
        "event-other-is-next-on-the-stack",
    ),
    (
        M::LoyaltyHearsAnyAbility,
        "activated-loyalty-is-any-ability",
    ),
    (M::LoyaltyPutCountsAsTaken, "loyalty-put-counts-as-taken"),
    (
        M::ActivatedForgetsItsSource,
        "activated-forgets-a-source-that-left",
    ),
    (
        M::ActivatedAimsAtObjectsAlone,
        "activated-aims-at-objects-alone",
    ),
    (
        M::ActivatedFindsAHostThatLeft,
        "activated-finds-a-host-that-left",
    ),
    (M::GoneEventOtherUnknown, "gone-event-other-unknown"),
    (
        M::ReflexiveForgetsWhatLeft,
        "reflexive-forgets-what-left",
    ),
    (
        M::GoneDamageSourceIsTheCard,
        "gone-damage-source-is-the-card",
    ),
    (
        M::GoneSourceIsFound,
        "gone-source-is-found",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::BecomesTargetSeatIgnored,
        &["603.2"],
        &["a-permanent-that-becomes-a-target-triggers-its-watcher"],
    ),
    (
        M::BecomesTargetFirstOnly,
        &["603.2"],
        &["a-permanent-that-becomes-a-target-triggers-its-watcher"],
    ),
    (
        M::BecomesTargetHearsThirtyTwo,
        &["601.2c"],
        &["a-watcher-triggers-for-each-of-thirty-four-creatures-that-become-targets-of-one-spell"],
    ),
    (
        M::TargetHeardInAnyZone,
        &["603.2"],
        &["a-card-in-a-graveyard-does-not-trigger-a-becomes-target-watcher"],
    ),
    (
        M::TargetedSpellUnheard,
        &["603.1b", "112.1"],
        &["a-real-creature-spell-that-becomes-a-target-draws-its-controller-a-card"],
    ),
    (
        M::TargetsAskedAfterCosts,
        &["601.2c"],
        &[
            "a-creature-does-not-hear-a-target-chosen-before-a-cost-gives-it-the-trigger",
            "a-threshold-creature-hears-the-spell-whose-delve-empties-the-graveyard",
            "an-aura-that-gives-a-becomes-target-trigger-is-sacrificed-for-the-spell-that-targets-its-host",
            "a-permanent-that-watches-every-target-is-sacrificed-for-the-spell-it-hears",
            "an-aura-is-sacrificed-for-the-spell-that-targets-its-host",
            "an-enchantment-that-gives-a-becomes-target-trigger-is-sacrificed-for-the-spell",
            "a-watcher-is-sacrificed-for-the-spell-whose-target-it-hears",
            "a-creature-is-sacrificed-for-the-spell-that-targets-it",
            "an-aura-that-destroys-a-targeted-host-is-sacrificed-for-the-spell",
        ],
    ),
    (
        M::TargetsAskedAfterCosts,
        &["602.2b"],
        &[
            "a-watcher-of-its-type-is-sacrificed-for-the-ability-it-hears",
            "a-watcher-is-sacrificed-for-the-ability-whose-target-it-hears",
            "a-creature-is-sacrificed-for-the-ability-that-targets-it",
            "a-creature-whose-land-tax-hears-a-target-is-sacrificed-for-the-ability",
            "a-creature-that-burns-who-targets-it-is-sacrificed-for-the-ability",
            "a-watcher-that-marks-its-targets-is-sacrificed-for-the-ability",
            "a-creature-that-costs-life-as-a-target-is-sacrificed-for-the-ability",
        ],
    ),
    (
        M::TargetsAskedAfterCosts,
        &["601.2c"],
        &[
            "an-aura-that-gives-ward-is-sacrificed-for-the-spell-that-targets-its-host",
            "an-equipment-that-gives-ward-is-sacrificed-for-the-spell-that-targets-its-host",
        ],
    ),
    (
        M::CastGroupIsTheSpell,
        &["601.2c", "608.2h"],
        &[
            "a-real-caster-gives-flying-to-each-creature-its-spell-targets",
            "a-real-land-a-spell-targets-is-none-of-those-creatures",
            "a-real-player-a-spell-targets-is-none-of-those-creatures",
            "a-real-spell-that-was-countered-still-had-its-targets",
            "a-real-spell-with-a-new-target-keeps-the-creature-it-was-cast-at",
            "a-real-emblem-takes-each-permanent-the-spell-targets",
        ],
    ),
    (
        M::CastGroupFirstTargetOnly,
        &["601.2c"],
        &[
            "a-real-caster-gives-flying-to-each-creature-its-spell-targets",
            "a-real-emblem-takes-each-permanent-the-spell-targets",
        ],
    ),
    (
        M::PlayerTargetAsksTheCaster,
        &["603.2"],
        &["a-real-artifact-counters-a-spell-that-targets-its-controller"],
    ),
    (
        M::PlayerTargetIsTheFirstPlayer,
        &["603.2"],
        &[
            "a-copied-ability-aimed-anew-is-heard-by-the-new-player-alone",
            "a-copied-ability-that-keeps-its-target-is-aimed-at-that-player-again",
            "a-copy-aimed-anew-at-the-first-player-is-heard-by-that-player-alone",
            "a-copy-aimed-anew-at-the-fourth-player-is-heard-by-that-player-alone",
            "a-copy-aimed-anew-at-the-second-player-is-heard-by-that-player-alone",
            "a-copy-aimed-anew-at-the-third-player-is-heard-by-that-player-alone",
            "a-copy-that-keeps-its-target-is-aimed-at-the-fourth-player-again",
            "a-copy-that-keeps-its-target-is-aimed-at-the-second-player-again",
            "a-copy-that-keeps-its-target-is-aimed-at-the-third-player-again",
            "a-copy-with-two-player-targets-is-heard-by-both-and-by-no-other",
        ],
    ),
    (
        M::BecomesTargetOfAnything,
        &["603.1", "603.2e", "607.2d"],
        &[
            "a-real-basic-land-drawn-first-in-a-turn-draws-a-card-and-no-other-land-does",
            "a-trigger-on-becoming-the-target-of-a-spell-does-not-hear-an-ability",
            "a-real-creature-hears-only-its-players-auras-on-its-players-creatures",
        ],
    ),
    (
        M::TargetedTurnNotWritten,
        &["603.1"],
        &["the-first-time-as-a-target-of-its-controller-each-turn-is-heard-once"],
    ),
    (
        M::TappedTurnNotWritten,
        &["701.26a"],
        &["a-real-creature-untaps-the-first-time-it-becomes-tapped-in-a-turn"],
    ),
    (
        M::TappedTurnReadsAnyMark,
        &["701.26a"],
        &["a-real-creature-that-cant-be-regenerated-still-becomes-tapped-for-the-first-time"],
    ),
    (
        M::FirstCounterNotWritten,
        &["603.1"],
        &["a-real-creature-counts-only-the-first-counters-of-the-turn-on-each-other-permanent"],
    ),
    (
        M::FirstCounterOfAnyKind,
        &["603.1"],
        &["a-real-creature-that-got-another-counter-first-still-hears-its-first-plus-one-counter"],
    ),
    (
        M::LeaveAliveHearsADeath,
        &["603.1", "614.6"],
        &[
            "a-real-token-that-dies-has-not-left-without-dying",
            "a-real-creature-exiled-instead-of-dying-left-without-dying",
        ],
    ),
    (
        M::EventOtherIsNextOnTheStack,
        &["603.2"],
        &["a-real-creature-counters-the-spell-that-made-it-a-target-not-the-trigger-below-it"],
    ),
    (
        M::LoyaltyHearsAnyAbility,
        &["603.2"],
        &["a-real-creature-burns-an-opponent-for-a-loyalty-ability-and-for-a-creature"],
    ),
    (
        M::LoyaltyPutCountsAsTaken,
        &["606.4", "603.4", "707.10"],
        &[
            "a-real-copy-of-a-loyalty-ability-removes-no-counters-and-is-not-heard",
            "a-real-trigger-hears-two-or-more-loyalty-counters-removed",
        ],
    ),
    (
        M::ActivatedForgetsItsSource,
        &["603.2"],
        &["a-real-creature-punishes-an-opponent-for-an-ability-of-a-creature-that-was-sacrificed"],
    ),
    (
        M::ActivatedForgetsItsSource,
        &["201.2a"],
        &[
            "a-real-creature-costs-an-opponent-life-for-an-ability-of-the-chosen-name-from-the-graveyard",
            "a-real-creature-costs-an-opponent-life-for-an-ability-of-the-chosen-name-from-the-hand",
        ],
    ),
    (
        M::ActivatedAimsAtObjectsAlone,
        &["603.2"],
        &["a-real-creature-copies-an-ability-that-targets-a-creature-or-a-player"],
    ),
    (
        M::ActivatedFindsAHostThatLeft,
        &["602.2b"],
        &["a-real-equipment-copies-no-ability-whose-cost-was-its-creature"],
    ),
    (
        M::ReflexiveForgetsWhatLeft,
        &["608.2h"],
        &["a-real-creature-that-died-still-deals-the-damage-that-was-paid-for"],
    ),
    (
        M::GoneEventOtherUnknown,
        &["608.2h"],
        &[
            "a-real-creature-poisons-the-controller-of-a-spell-and-of-a-creature-that-dealt-it-damage",
            "a-real-creature-mills-the-controller-of-each-source-for-its-own-damage",
            "a-real-creature-has-the-attacking-player-sacrifice-as-much-as-it-was-dealt",
        ],
    ),
    (
        M::GoneSourceIsFound,
        &["400.7"],
        &["a-real-permanent-sacrificed-for-its-damage-is-not-returned"],
    ),
    (
        M::GoneDamageSourceIsTheCard,
        &["608.2h"],
        &["a-real-creature-poisons-who-controlled-a-creature-sacrificed-to-deal-it-damage"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::BecomesTargetSeatIgnored, "gx-core::trigger::program"),
    (
        M::BecomesTargetFirstOnly,
        "gx-core::trigger::becomes_target",
    ),
    (
        M::BecomesTargetHearsThirtyTwo,
        "gx-core::trigger::becomes_target",
    ),
    (M::TargetHeardInAnyZone, "gx-core::trigger::program"),
    (M::TargetedSpellUnheard, "gx-core::trigger::program"),
    (
        M::TargetsAskedAfterCosts,
        "gx-core::trigger::becomes_target",
    ),
    (M::CastGroupIsTheSpell, "gx-core::trigger::group"),
    (M::CastGroupFirstTargetOnly, "gx-core::trigger::group"),
    (M::BecomesTargetOfAnything, "gx-core::trigger::program"),
    (M::PlayerTargetAsksTheCaster, "gx-core::trigger::program::keyword"),
    (M::PlayerTargetIsTheFirstPlayer, "gx-core::trigger::becomes_target"),
    (M::TargetedTurnNotWritten, "gx-core::trigger::becomes_target"),
    (M::TappedTurnNotWritten, "gx-core::trigger::tapped"),
    (M::TappedTurnReadsAnyMark, "gx-core::trigger::cond"),
    (M::FirstCounterNotWritten, "gx-core::trigger::tapped"),
    (M::FirstCounterOfAnyKind, "gx-core::trigger::tapped"),
    (M::LeaveAliveHearsADeath, "gx-view::trig_index::classes"),
    (M::EventOtherIsNextOnTheStack, "gx-core::trigger::group"),
    (M::LoyaltyHearsAnyAbility, "gx-core::trigger::program"),
    (
        M::LoyaltyPutCountsAsTaken,
        "gx-core::control::activate::costs::loyalty",
    ),
    (M::ActivatedForgetsItsSource, "gx-core::trigger::activated"),
    (M::ActivatedAimsAtObjectsAlone, "gx-core::trigger::cond"),
    (
        M::ActivatedFindsAHostThatLeft,
        "gx-core::trigger::activated",
    ),
    (M::GoneEventOtherUnknown, "gx-core::act::lki::read"),
    (M::ReflexiveForgetsWhatLeft, "gx-core::trigger::link"),
    (M::GoneDamageSourceIsTheCard, "gx-core::trigger::image"),
    (M::GoneSourceIsFound, "gx-core::trigger::image"),
];
