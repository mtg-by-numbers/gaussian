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
    // fam-periods
    /// A window of one player's turns is open in every player's (CR 102.1).
    WindowAnyTurn,
    /// A window of one step is open in every step (CR 500.1).
    StepWindowAnyStep,
    /// A combat phase an effect added is still "the first of the turn" (CR 500.8).
    AddedCombatIsFirst,
    /// A trigger whose event names a part of the turn fires in any other (CR 505.1, 506.1).
    TrigWindowIgnored,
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
    (M::WindowAnyTurn, "window-any-players-turn"),
    (M::StepWindowAnyStep, "step-window-any-step"),
    (M::AddedCombatIsFirst, "first-combat-phase-is-any"),
    (M::TrigWindowIgnored, "trigger-window-ignored"),
];

/// No rule-wide mutants.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario stems each kills.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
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
    (M::WindowAnyTurn, &["506.8c"], &["a-real-spell-of-combat-on-an-opponents-turn-is-not-cast-in-its-casters-own"]),
    (M::StepWindowAnyStep, &["602.5"], &["a-real-ability-of-any-upkeep-step-is-offered-in-another-players-upkeep-only"]),
    (M::StepWindowAnyStep, &["601.3"], &["a-real-spell-of-its-casters-end-step-waits-for-that-players-own"]),
    (M::AddedCombatIsFirst, &["500.8"], &["a-real-if-of-the-first-combat-phase-adds-one-more-and-not-a-third"]),
    (M::AddedCombatIsFirst, &["500.8"], &["a-real-if-of-the-first-combat-phase-is-read-as-the-attack-resolves"]),
    (M::ActIgnored, &["506.1"], &["a-real-ability-barred-during-combat-is-back-after-it"]),
    (M::CastIgnored, &["601.3"], &["a-real-spell-after-an-opponents-upkeep-waits-for-the-draw-step"]),
    (M::ActIgnored, &["506.8b"], &["a-real-ability-before-blockers-closes-when-the-block-is-made"]),
    (M::TrigWindowIgnored, &["505.1"], &["a-real-trigger-of-a-spell-cast-in-your-main-phase-is-silent-in-combat"]),
    (M::TrigWindowIgnored, &["506.1"], &["a-real-trigger-of-dying-during-combat-is-silent-in-the-main-phase"]),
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
    (M::WindowAnyTurn, "gx-core::control::cast::turn_bound"),
    (M::StepWindowAnyStep, "gx-core::control::cast::turn_bound"),
    (M::AddedCombatIsFirst, "gx-core::control::cast::turn_bound"),
    (M::TrigWindowIgnored, "gx-core::trigger::cond"),
];
