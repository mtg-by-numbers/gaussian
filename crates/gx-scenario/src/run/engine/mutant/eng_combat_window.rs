// group: EngCombatWindow + HOMES + SCOPED + POINTS
//! Wrong engines for combat timing windows (CR 506.8, 506.8a-506.8e, 506.8g)
//! and the turn bound beside them (CR 601.3).

group! {
    EngCombatWindow;
    /// Spell combat timing window ignored (CR 506.8).
    CastIgnored,
    /// "Before attackers" stays open with zero attackers declared (CR 506.8a).
    BeforeAtkZero,
    /// "Before blockers" stays open with zero blockers declared (CR 506.8b).
    BeforeBlkZero,
    /// "During combat before blockers" closes after the first combat (CR 506.8c).
    DuringCombatFirstOnly,
    /// Bare combat-point window reopens in a second combat phase (CR 506.8d).
    FirstCombatLater,
    /// Skipped blockers/damage leaves "before blockers" open in end of combat (CR 506.8e).
    BeforeBlkOpenInEndCombat,
    /// A skipped combat phase leaves "before combat damage" open in the second main phase (CR 506.8e).
    BeforeDmgOpenInMain2,
    /// A "during combat before blockers" window also opens in the first main phase (CR 506.8).
    CombatWindowOpensInMain1,
    /// "Before attackers are declared" stays open throughout the declare attackers step (CR 506.8g, 506.8a).
    BeforeAtkOpenInDeclareStep,
    /// Activated ability combat timing window ignored (CR 506.8g).
    ActIgnored,
    /// An attacker made blocked by an effect is not marked blocked (CR 509.1h).
    BecomeBlockedUnmarked,
    /// An attacker an effect makes blocked announces no "becomes blocked" (CR 509.3c).
    BecomeBlockedUnannounced,
    /// "After blockers" opens in a combat phase whose declare blockers step is skipped (CR 506.8f).
    AfterBlkSkipped,
    /// A bound on the caster's first turns refuses the cast in other players'
    /// turns too (CR 109.5).
    TurnBoundBindsOtherTurns,
    /// "Not during your first, second, or third turns" is over on the third (wrong, CR 601.3).
    TurnBoundEndsEarly,
    /// It still holds on the fourth (wrong, CR 601.3).
    TurnBoundEndsLate,
    // fam-periods
    /// A window of one player's turns is open in every player's (CR 102.1).
    WindowAnyTurn,
    /// A window of one step is open in every step (CR 500.1).
    StepWindowAnyStep,
    /// A combat phase an effect added is still "the first of the turn" (CR 500.8).
    AddedCombatIsFirst,
    /// A trigger whose event names a part of the turn fires in any other (CR 505.1, 506.1).
    TrigWindowIgnored,
    /// "After this main phase" adds its phases after a phase of any kind (wrong, CR 505.1, 500.8).
    AddedPairAfterAnyPhase,
    /// A combat phase added with a main phase after it comes alone (wrong, CR 500.8).
    AddedCombatWithoutItsMain,
    /// A combat phase added in a second main phase waits for an older pair's main phase (wrong, CR 500.8).
    AddedCombatWaitsForOlderMain,
    /// The main phase added with a combat phase goes when that combat is skipped (wrong, CR 500.11).
    SkippedCombatTakesItsMain,
    /// Equal added phases that wait come once (wrong, CR 500.8).
    RepeatedAddedPhaseComesOnce,
    /// An added phase is forgotten while another waits to follow it (wrong, CR 500.8).
    AwaitedPhaseIsForgotten,
    /// A step added after this step comes after its phase (wrong, CR 500.9).
    AddedPartAfterThePhase,
    /// No upkeep that began is counted, so each is the first (wrong, CR 603.2).
    UpkeepWatchCountsNone,
    /// A permanent is turned face up by its owner, whoever's action or effect it is (wrong, CR 116.2b, 608.2c).
    TurnedUpByItsOwner,
    /// A creature that became tapped after it was declared as an attacker counts as tapped by that (wrong, CR 508.1f).
    AttackerAlwaysBeingDeclared,
    /// A step added after a phase comes after an older added phase of the same kind (wrong, CR 500.8).
    AddedStepWaitsForOlderPhase,
    /// "During combat on your turn before blockers" is open in the first combat phase alone (wrong, CR 506.8c).
    /// Front toggle `combat-part-apart-in-a-named-turn`.
    NamedTurnFirstCombatOnly,
    /// `FIRST_END_STEP` holds during an added second end step too (wrong, CR 513.1, 500.8).
    FirstEndStepAllowsSecond,
    /// `EXTRA_TURN` never holds, so "during extra turns" restrictions are ignored (wrong, CR 500.7).
    ExtraTurnWindowIgnored,
}

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::NamedTurnFirstCombatOnly => Some("combat-part-apart-in-a-named-turn"),
        _ => None,
    }
}

/// Engine point names.
pub const POINTS: &[(M, &str)] = &[
    (M::CastIgnored, "cast-combat-window-ignored"),
    (M::BeforeAtkZero, "before-attackers-allows-zero-declared"),
    (M::BeforeBlkZero, "before-blockers-allows-zero-declared"),
    (M::DuringCombatFirstOnly, "during-combat-first-phase-only"),
    (M::FirstCombatLater, "first-combat-allows-later-combat"),
    (M::BeforeBlkOpenInEndCombat, "before-skipped-allows-end-combat"),
    (M::ActIgnored, "activate-combat-window-ignored"),
    (M::CombatWindowOpensInMain1, "combat-window-opens-in-main1"),
    (M::BeforeAtkOpenInDeclareStep, "act-before-attackers-open-in-declare-step"),
    (M::BeforeDmgOpenInMain2, "before-skipped-combat-allows-main2"),
    (M::BecomeBlockedUnmarked, "become-blocked-unmarked"),
    (M::BecomeBlockedUnannounced, "become-blocked-unannounced"),
    (M::AfterBlkSkipped, "after-blockers-opens-when-skipped"),
    (M::TurnBoundBindsOtherTurns, "turn-bound-binds-other-turns"),
    (M::TurnBoundEndsEarly, "turn-bound-ends-early"),
    (M::TurnBoundEndsLate, "turn-bound-ends-late"),
    (M::WindowAnyTurn, "window-any-players-turn"),
    (M::StepWindowAnyStep, "step-window-any-step"),
    (M::AddedCombatIsFirst, "first-combat-phase-is-any"),
    (M::TrigWindowIgnored, "trigger-window-ignored"),
    (M::AddedPairAfterAnyPhase, "added-pair-after-any-phase"),
    (M::AddedCombatWithoutItsMain, "added-combat-without-its-main"),
    (M::AddedCombatWaitsForOlderMain, "added-combat-waits-for-an-older-main"),
    (M::SkippedCombatTakesItsMain, "skipped-combat-takes-its-added-main"),
    (M::RepeatedAddedPhaseComesOnce, "repeated-added-phase-comes-once"),
    (M::AwaitedPhaseIsForgotten, "awaited-phase-is-forgotten"),
    (M::AddedPartAfterThePhase, "added-part-after-the-phase"),
    (M::UpkeepWatchCountsNone, "upkeep-watch-counts-none"),
    (M::TurnedUpByItsOwner, "turned-up-by-its-owner"),
    (M::AttackerAlwaysBeingDeclared, "attacker-is-always-being-declared"),
    (M::AddedStepWaitsForOlderPhase, "added-step-waits-for-an-older-phase"),
    (M::FirstEndStepAllowsSecond, "first-end-step-allows-second"),
    (M::ExtraTurnWindowIgnored, "extra-turn-window-ignored"),
];

/// No rule-wide mutants.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario stems each kills.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::NamedTurnFirstCombatOnly,
        &["506.8c"],
        &["a-real-instant-of-its-casters-own-combats-works-in-the-second-one-too"],
    ),
    (M::CastIgnored, &["506.8"], &[
        "before-blockers-declared-closes-even-with-no-blockers",
        "before-combat-damage-closes-after-the-first-combat-phase",
    ]),
    (M::CombatWindowOpensInMain1, &["506.8"], &["before-blockers-declared-closes-even-with-no-blockers"]),
    (M::BeforeAtkOpenInDeclareStep, &["506.8g"], &["before-attackers-declared-closes-even-with-no-attackers"]),
    (M::BeforeAtkZero, &["506.8a"], &["before-attackers-declared-closes-even-with-no-attackers"]),
    (M::BeforeBlkZero, &["506.8b"], &["before-blockers-declared-closes-even-with-no-blockers"]),
    (M::DuringCombatFirstOnly, &["506.8c"], &["during-combat-before-blockers-works-in-a-second-combat-phase"]),
    (M::FirstCombatLater, &["506.8d"], &["before-combat-damage-closes-after-the-first-combat-phase"]),
    (M::BeforeBlkOpenInEndCombat, &["506.8e"], &["before-blockers-closes-at-end-of-combat-when-blockers-are-skipped"]),
    (M::BeforeDmgOpenInMain2, &["506.8e"], &["before-combat-damage-closes-when-the-combat-phase-is-skipped"]),
    (M::ActIgnored, &["506.8g"], &[
        "before-attackers-declared-closes-even-with-no-attackers",
        "before-combat-damage-closes-after-the-first-combat-phase",
    ]),
    (M::BecomeBlockedUnmarked, &["506.8f"], &[
        "a-spell-after-blockers-makes-an-unblocked-attacker-blocked",
        "an-attacker-made-blocked-by-an-ability-after-blockers",
    ]),
    (M::AfterBlkSkipped, &["506.8f"], &["after-blockers-closes-when-the-declare-blockers-step-is-skipped"]),
    (M::BecomeBlockedUnannounced, &["509.3c"], &["an-attacker-made-blocked-by-a-spell-becomes-blocked"]),
    (M::TurnBoundBindsOtherTurns, &["101.2"], &["a-real-spell-barred-in-its-casters-first-turns-is-cast-in-an-opponents-turn"]),
    (M::TurnBoundEndsEarly, &["101.2"], &["a-real-planeswalker-is-cast-from-its-players-fourth-turn-on"]),
    (M::TurnBoundEndsLate, &["101.2"], &["a-real-planeswalker-is-cast-from-its-players-fourth-turn-on"]),
    (M::WindowAnyTurn, &["506.8c"], &["a-real-spell-of-combat-on-an-opponents-turn-is-not-cast-in-its-casters-own"]),
    (M::StepWindowAnyStep, &["602.5"], &["a-real-ability-of-any-upkeep-step-is-offered-in-another-players-upkeep-only"]),
    (M::StepWindowAnyStep, &["601.3"], &["a-real-spell-of-its-casters-end-step-waits-for-that-players-own"]),
    (M::AddedCombatIsFirst, &["500.8"], &["a-real-if-of-the-first-combat-phase-adds-one-more-and-not-a-third"]),
    (M::AddedCombatIsFirst, &["500.8"], &["a-real-if-of-the-first-combat-phase-is-read-as-the-attack-resolves"]),
    (M::ActIgnored, &["506.1"], &["a-real-ability-barred-during-combat-is-back-after-it"]),
    (M::CastIgnored, &["601.3"], &["a-real-spell-after-an-opponents-upkeep-waits-for-the-draw-step"]),
    (M::ActIgnored, &["506.8b"], &["a-real-ability-before-blockers-closes-when-the-block-is-made"]),
    (M::TrigWindowIgnored, &["505.1"], &["a-real-trigger-of-a-spell-cast-in-your-main-phase-is-silent-in-combat"]),
    (M::AddedPairAfterAnyPhase, &["505.1"], &[
        "a-real-pair-of-phases-after-this-main-phase-is-not-added-in-combat",
        "four-real-sorceries-and-a-flashback-in-the-end-of-combat-step-add-no-phase",
    ]),
    (M::AddedCombatWaitsForOlderMain, &["500.8"], &[
        "a-real-combat-added-after-a-pair-in-a-second-main-phase-comes-before-it",
    ]),
    (M::RepeatedAddedPhaseComesOnce, &["500.8"], &[
        "a-real-ability-activated-nine-times-in-one-combat-adds-nine-combats",
        "a-real-enchantment-activated-twenty-times-in-a-turn-adds-twenty-pairs-of-phases",
        "a-real-combat-added-twice-in-an-added-main-phase-comes-twice",
    ]),
    (M::AwaitedPhaseIsForgotten, &["500.8"], &[
        "a-real-main-phase-with-two-combats-added-is-followed-by-both-and-by-the-turns-own",
    ]),
    (M::SkippedCombatTakesItsMain, &["500.11"], &[
        "a-real-skip-of-an-added-combat-leaves-the-main-phase-after-it",
        "a-real-skip-takes-one-of-two-combats-added-in-a-second-main-phase",
    ]),
    (M::AddedCombatWithoutItsMain, &["500.8"], &[
        "a-real-turn-of-seven-added-combats-in-four-phases-has-room",
        "a-real-sorcery-in-a-main-phase-adds-a-combat-and-a-main-phase",
        "two-real-pairs-of-phases-added-in-one-main-phase-run-one-pair-after-the-other",
        "a-real-pair-of-phases-added-in-an-added-main-phase-follows-that-phase",
    ]),
    (M::TrigWindowIgnored, &["506.1"], &["a-real-trigger-of-dying-during-combat-is-silent-in-the-main-phase"]),
    (M::AddedPartAfterThePhase, &["500.9"], &["two-real-curses-add-an-upkeep-step-each-after-the-first"]),
    (M::UpkeepWatchCountsNone, &["500.9"], &[ "two-real-curses-add-an-upkeep-step-each-after-the-first"]),
    (M::TurnedUpByItsOwner, &["603.1"], &["a-discard-is-spared-by-a-permanent-its-player-turned-face-up-this-turn"]),
    (M::AttackerAlwaysBeingDeclared, &["702.20b"], &["a-real-enchantment-hears-an-attacker-with-vigilance-tapped-after-the-declaration"]),
    (M::AddedStepWaitsForOlderPhase, &["500.8"], &["a-real-upkeep-step-added-later-comes-before-a-combat-phase-added-earlier"]),
    (M::FirstEndStepAllowsSecond, &["500.8", "513.1"], &["a-real-end-step-blink-adds-one-extra-end-step-only-on-first-end-step"]),
    (M::ExtraTurnWindowIgnored, &["500.1"], &["a-real-extra-turn-sphinx-takes-extra-turn-and-cant-attack-in-extra-turn"]),
];

/// Module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CastIgnored, "gx-core::control::cast::turn_bound"),
    (M::BeforeAtkZero, "gx-core::control::cast::turn_bound"),
    (M::BeforeBlkZero, "gx-core::control::cast::turn_bound"),
    (M::DuringCombatFirstOnly, "gx-core::control::cast::turn_bound"),
    (M::FirstCombatLater, "gx-core::control::cast::turn_bound"),
    (M::BeforeBlkOpenInEndCombat, "gx-core::control::cast::turn_bound"),
    (M::BeforeDmgOpenInMain2, "gx-core::control::cast::turn_bound"),
    (M::ActIgnored, "gx-core::control::activate::costs::requires"),
    (M::CombatWindowOpensInMain1, "gx-core::control::cast::turn_bound"),
    (M::BeforeAtkOpenInDeclareStep, "gx-core::control::cast::turn_bound"),
    (M::BecomeBlockedUnmarked, "gx-state::event::emit::combat"),
    (M::BecomeBlockedUnannounced, "gx-core::exec::enter_blocking"),
    (M::AfterBlkSkipped, "gx-core::control::cast::turn_bound"),
    (M::TurnBoundBindsOtherTurns, "gx-core::control::cast::turn_bound"),
    (M::TurnBoundEndsEarly, "gx-core::control::cast::turn_bound"),
    (M::TurnBoundEndsLate, "gx-core::control::cast::turn_bound"),
    (M::WindowAnyTurn, "gx-core::control::cast::turn_bound"),
    (M::StepWindowAnyStep, "gx-core::control::cast::turn_bound"),
    (M::AddedCombatIsFirst, "gx-core::control::cast::turn_bound"),
    (M::TrigWindowIgnored, "gx-core::trigger::cond"),
    (M::AddedPairAfterAnyPhase, "gx-core::exec::route"),
    (M::AddedCombatWithoutItsMain, "gx-core::exec::route"),
    (M::AddedCombatWaitsForOlderMain, "gx-core::control::turn"),
    (M::SkippedCombatTakesItsMain, "gx-core::control::turn"),
    (M::RepeatedAddedPhaseComesOnce, "gx-core::control::turn"),
    (M::AwaitedPhaseIsForgotten, "gx-core::control::turn"),
    (M::AddedPartAfterThePhase, "gx-core::exec::m1p_combat"),
    (M::UpkeepWatchCountsNone, "gx-core::act::tally::acts"),
    (M::TurnedUpByItsOwner, "gx-core::exec::faces"),
    (M::AttackerAlwaysBeingDeclared, "gx-core::control::combat::declared"),
    (M::AddedStepWaitsForOlderPhase, "gx-core::control::turn"),
    (M::NamedTurnFirstCombatOnly, "gx-front::lower::period"),
    (M::FirstEndStepAllowsSecond, "gx-core::control::cast::turn_bound"),
    (M::ExtraTurnWindowIgnored, "gx-core::control::cast::turn_bound"),
];
