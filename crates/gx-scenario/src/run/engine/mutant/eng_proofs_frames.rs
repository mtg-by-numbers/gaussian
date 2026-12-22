// group: EngProofsFrames + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_proofs_frames`: engine points for a
//! chapter ability that outlives its Saga (CR 715.2a), a Class level kept
//! after the permanent stops being a Class (CR 717.2b) and a resolved rad
//! ability that leaves the stack (CR 608.2n). A variant is a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngProofsFrames;
    /// A triggered ability on the stack is removed at resolution when its
    /// source is no longer the same object, as if a chapter ability were not
    /// independent of its Saga (CR 715.2a, 603.3).
    TriggeredNeedsItsSource,
    /// A Class that is no longer an enchantment is read at level 1, as if the
    /// level were not a designation of the permanent (CR 717.2b).
    ClassLevelEndsWithItsType,
    /// The rad ability stays on the stack once it has resolved, so it
    /// resolves again (CR 608.2n, 122.1i).
    RadAbilityStaysOnStack,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TriggeredNeedsItsSource, "triggered-needs-its-source"),
    (M::ClassLevelEndsWithItsType, "class-level-ends-with-its-type"),
    (M::RadAbilityStaysOnStack, "rad-ability-stays-on-stack"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TriggeredNeedsItsSource,
        &["715.2a"],
        &["a-chapter-ability-is-a-triggered-ability-that-outlives-its-saga"],
    ),
    (
        M::TriggeredNeedsItsSource,
        &["715.2"],
        &["a-chapter-ability-is-a-triggered-ability-that-outlives-its-saga"],
    ),
    (
        M::ClassLevelEndsWithItsType,
        &["717.2b"],
        &["a-class-that-stops-being-a-class-keeps-its-level"],
    ),
    (
        M::RadAbilityStaysOnStack,
        &["122.1i", "608.2n"],
        &["rad-ability-leaves-the-stack-once-it-resolves"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TriggeredNeedsItsSource, "gx-core::trigger::resolving"),
    (M::ClassLevelEndsWithItsType, "gx-core::control::activate::class"),
    (M::RadAbilityStaysOnStack, "gx-core::control::resolve"),
];
