// group: RulesScnVzD2 + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::rules_scn_vz_d2`: engine points for the
//! monarch, Saga, Class and Case rules (CR 715.4, 717.3, 720.3a, 726.1, 726.3,
//! 726.4). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    RulesScnVzD2;
    /// With no monarch, the active seat draws at its end step as if it were
    /// the monarch (wrong, CR 726.1).
    MonarchDrawWithNoMonarch,
    /// Becoming the monarch while already the monarch designates the seat
    /// again (wrong, CR 726.3).
    MonarchAgainDesignatesAgain,
    /// A leaving monarch's crown goes to the next seat after the leaver, not
    /// to the active seat (wrong, CR 726.4).
    MonarchHeirAfterHolder,
    /// The active seat inherits the crown even while it is leaving the game
    /// (wrong, CR 726.4).
    MonarchHeirLeavingActive,
    /// Only the final chapter ability on the stack holds a Saga (wrong,
    /// CR 715.4).
    SagaHoldFinalOnly,
    /// A Saga is sacrificed only at exactly its final chapter number of lore
    /// counters (wrong, CR 715.4).
    SagaFinalExactCount,
    /// A Class's unbarred triggered ability stops triggering above level 1
    /// (wrong, CR 717.3).
    ClassUnbarredTriggerLapses,
    /// A Class's unbarred activated ability stops being activatable above
    /// level 1 (wrong, CR 717.3).
    ClassUnbarredActivatedLapses,
    /// A "your step" trigger fires on any seat's step (wrong, CR 720.3a).
    StepTriggerAnySeat,
    /// What the monarch controls, the controller of the static's source controls instead (wrong, CR
    /// 726.5).
    CrownControlIsTheAurasControllers,
    /// What the monarch controls stays with the first of them as the crown moves (wrong, CR 726.5,
    /// 611.3a).
    CrownControlNotRewalked,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::MonarchDrawWithNoMonarch, "monarch-draw-with-no-monarch"),
    (M::MonarchAgainDesignatesAgain, "monarch-again-designates-again"),
    (M::MonarchHeirAfterHolder, "monarch-heir-after-holder"),
    (M::MonarchHeirLeavingActive, "monarch-heir-leaving-active"),
    (M::SagaHoldFinalOnly, "saga-hold-final-only"),
    (M::SagaFinalExactCount, "saga-final-exact-count"),
    (M::ClassUnbarredTriggerLapses, "class-unbarred-trigger-lapses"),
    (M::ClassUnbarredActivatedLapses, "class-unbarred-activated-lapses"),
    (M::StepTriggerAnySeat, "step-trigger-any-seat"),
    (
        M::CrownControlIsTheAurasControllers,
        "crown-control-is-the-auras-controllers",
    ),
    (M::CrownControlNotRewalked, "crown-control-not-rewalked"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::MonarchDrawWithNoMonarch,
        &["726.1"],
        &["with-no-monarch-no-seat-draws-for-the-crown-at-its-end-step"],
    ),
    (
        M::MonarchAgainDesignatesAgain,
        &["726.3"],
        &["two-attackers-hitting-the-monarch-leave-one-monarch"],
    ),
    (
        M::MonarchHeirAfterHolder,
        &["726.4"],
        &[
            "a-monarch-who-loses-at-zero-life-hands-the-crown-to-the-active-seat",
            "a-leaving-monarch-hands-the-crown-to-the-active-seat",
        ],
    ),
    (
        M::MonarchHeirLeavingActive,
        &["726.4"],
        &[
            "a-monarch-leaving-with-the-active-seat-hands-the-crown-to-the-next-seat",
            "a-leaving-active-monarch-hands-the-crown-down-the-turn-order",
        ],
    ),
    (
        M::SagaHoldFinalOnly,
        &["715.4"],
        &["a-saga-past-its-final-chapter-stays-while-an-earlier-chapter-waits"],
    ),
    (
        M::SagaFinalExactCount,
        &["715.4"],
        &["a-saga-with-more-lore-counters-than-chapters-is-sacrificed"],
    ),
    (
        M::ClassUnbarredTriggerLapses,
        &["717.3"],
        &["an-unbarred-trigger-still-triggers-after-the-class-gains-a-level"],
    ),
    (
        M::ClassUnbarredActivatedLapses,
        &["717.3"],
        &["an-unbarred-activated-ability-works-after-the-class-gains-a-level"],
    ),
    (
        M::StepTriggerAnySeat,
        &["720.3a"],
        &["a-case-is-not-solved-at-an-opponents-end-step"],
    ),
    (
        M::CrownControlIsTheAurasControllers,
        &["726.5", "726.4"],
        &[
            "a-real-aura-gives-its-creature-to-each-new-monarch",
            "a-real-aura-does-nothing-until-there-is-a-monarch",
            "a-real-aura-passes-its-creature-on-as-the-monarch-leaves",
            "a-real-creature-of-the-monarch-attacks-anyone-but-the-auras-player",
        ],
    ),
    (
        M::CrownControlNotRewalked,
        &["726.5", "506.4"],
        &[
            "a-real-aura-gives-its-creature-to-each-new-monarch",
            "a-real-aura-does-nothing-until-there-is-a-monarch",
            "a-real-aura-of-the-monarch-is-later-than-a-control-aura",
            "a-real-attacker-of-the-monarch-is-out-of-combat-as-the-crown-moves",
            "a-real-blocker-of-the-monarch-is-out-of-combat-as-the-crown-is-taken",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::MonarchDrawWithNoMonarch, "gx-core::trigger::inherent"),
    (M::MonarchAgainDesignatesAgain, "gx-core::trigger::inherent"),
    (M::MonarchHeirAfterHolder, "gx-core::control::leave::designations"),
    (M::MonarchHeirLeavingActive, "gx-core::control::leave::designations"),
    (M::SagaHoldFinalOnly, "gx-core::control::sba::saga"),
    (M::SagaFinalExactCount, "gx-view::sba_cand::saga"),
    (M::ClassUnbarredTriggerLapses, "gx-view::trig_index::rebuild"),
    (M::ClassUnbarredActivatedLapses, "gx-core::control::activate::class"),
    (M::StepTriggerAnySeat, "gx-core::trigger::program"),
    (M::CrownControlIsTheAurasControllers, "gx-view::chars::chosen"),
    (M::CrownControlNotRewalked, "gx-view::ce::build"),
];
