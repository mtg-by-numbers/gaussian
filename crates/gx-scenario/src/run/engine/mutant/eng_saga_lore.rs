//! `gx-scenario::run::engine::mutant::eng_saga_lore`: engine points for the
//! Saga lore turn-based action and the final-chapter hold (CR 505.4, 703.4f, 715.3c,
//! 715.4). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in
//! a debug build only. To add one: a variant, a `POINTS` row, a `SCOPED` row,
//! a `HOMES` row and the `on(..)` call site.

group! {
    EngSagaLore;
    /// The precombat-main lore action puts no counter on any Saga (CR 715.3c, 703.4f).
    LoreStepAddsNothing,
    /// The lore action also counts Sagas the active player does not control (CR 715.3c).
    LoreStepAnyController,
    /// The lore action skips the "has a chapter ability" test (CR 715.3c, 703.4f).
    LoreStepIgnoresChapterTest,
    /// The final-chapter sacrifice ignores a chapter ability on the stack (CR 715.4).
    SagaHoldIgnoresStack,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LoreStepAddsNothing, "lore-step-adds-nothing"),
    (M::LoreStepAnyController, "lore-step-any-controller"),
    (M::LoreStepIgnoresChapterTest, "lore-step-ignores-chapter-test"),
    (M::SagaHoldIgnoresStack, "saga-hold-ignores-stack"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LoreStepAddsNothing,
        &["715.3c", "703.4f", "505.4"],
        &["its-controllers-precombat-main-phase-adds-a-lore-counter-and-chapter-ii-triggers"],
    ),
    (
        M::LoreStepAnyController,
        &["715.3c", "505.4"],
        &["an-opponents-precombat-main-phase-adds-no-lore-counter-to-it"],
    ),
    (
        M::LoreStepIgnoresChapterTest,
        &["715.3c"],
        &["after-losing-all-abilities-it-gets-no-lore-counter-and-is-not-sacrificed"],
    ),
    (
        M::SagaHoldIgnoresStack,
        &["715.4"],
        &["it-stays-while-its-final-chapter-is-on-the-stack-and-is-sacrificed-after-it-resolves"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LoreStepAddsNothing, "gx-core::control::step::lore"),
    (M::LoreStepAnyController, "gx-core::control::step::lore"),
    (M::LoreStepIgnoresChapterTest, "gx-core::control::step::lore"),
    (M::SagaHoldIgnoresStack, "gx-core::control::sba::saga"),
];
