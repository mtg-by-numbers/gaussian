// group: EngCombatWindow + HOMES + SCOPED + POINTS
//! Wrong engines for combat timing windows (CR 506.8, 506.8a-506.8e, 506.8g).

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
    SkippedEndCombat,
    /// A skipped combat phase leaves "before combat damage" open in the second main phase (CR 506.8e).
    SkippedCombatMain2,
    /// Activated ability combat timing window ignored (CR 506.8g).
    ActIgnored,
}

/// Engine point names.
pub const POINTS: &[(M, &str)] = &[
    (M::CastIgnored, "cast-combat-window-ignored"),
    (M::BeforeAtkZero, "before-attackers-allows-zero-declared"),
    (M::BeforeBlkZero, "before-blockers-allows-zero-declared"),
    (M::DuringCombatFirstOnly, "during-combat-first-phase-only"),
    (M::FirstCombatLater, "first-combat-allows-later-combat"),
    (M::SkippedEndCombat, "before-skipped-allows-end-combat"),
    (M::ActIgnored, "activate-combat-window-ignored"),
    (M::SkippedCombatMain2, "before-skipped-combat-allows-main2"),
];

/// No rule-wide mutants.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario stems each kills.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::CastIgnored, &["506.8"], &[
        "before-blockers-declared-closes-even-with-no-blockers",
        "before-combat-damage-closes-after-the-first-combat-phase",
    ]),
    (M::BeforeAtkZero, &["506.8a"], &["before-attackers-declared-closes-even-with-no-attackers"]),
    (M::BeforeBlkZero, &["506.8b"], &["before-blockers-declared-closes-even-with-no-blockers"]),
    (M::DuringCombatFirstOnly, &["506.8c"], &["during-combat-before-blockers-works-in-a-second-combat-phase"]),
    (M::FirstCombatLater, &["506.8d"], &["before-combat-damage-closes-after-the-first-combat-phase"]),
    (M::SkippedEndCombat, &["506.8e"], &["before-blockers-closes-at-end-of-combat-when-blockers-are-skipped"]),
    (M::SkippedCombatMain2, &["506.8e"], &["before-combat-damage-closes-when-the-combat-phase-is-skipped"]),
    (M::ActIgnored, &["506.8g"], &[
        "before-attackers-declared-closes-even-with-no-attackers",
        "before-combat-damage-closes-after-the-first-combat-phase",
    ]),
];

/// Module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CastIgnored, "gx-core::control::cast::turn_bound"),
    (M::BeforeAtkZero, "gx-core::control::cast::turn_bound"),
    (M::BeforeBlkZero, "gx-core::control::cast::turn_bound"),
    (M::DuringCombatFirstOnly, "gx-core::control::cast::turn_bound"),
    (M::FirstCombatLater, "gx-core::control::cast::turn_bound"),
    (M::SkippedEndCombat, "gx-core::control::cast::turn_bound"),
    (M::SkippedCombatMain2, "gx-core::control::cast::turn_bound"),
    (M::ActIgnored, "gx-core::control::activate::costs::requires"),
];
