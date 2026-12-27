// group: Cr614ReplacePoints + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_614_replace_points`: engine points for
//! the replacement-effect rules of CR 614 that only a store-rewriting or
//! card-rewriting wrong engine used to prove (#6230). Each variant turns on one
//! `gx_state::mutant` point, a one-line wrong branch in `gx-core` where the rule
//! is carried out: the step frame, the `DRAW` and `DEAL_DAMAGE` ops, the
//! replacement probe, regeneration, an entering permanent's own entry and the
//! `Replace` frame's load. Compiled in a debug build only.

group! {
    Cr614ReplacePoints;
    /// A permanent's own "enters tapped" is read only when it resolves as a
    /// spell, not when it is put onto the battlefield (CR 614.1d).
    EntersTappedOnlyFromStack,
    /// A waiting run loads with no applied set, so a replacement applies again
    /// to an event it already modified (CR 614.5).
    LoadedRunsLoseAppliedSets,
    /// A draw of no cards proposes one draw (CR 614.7).
    DrawOfNoneProposesOne,
    /// 0 damage is proposed, so a replacement that adds to it deals damage
    /// (CR 614.7a).
    ZeroDamageProposed,
    /// Regeneration's actions happen and the destruction too (CR 614.8).
    RegenerationKeepsDestruction,
    /// A step whose beginning was replaced with nothing still runs (CR 614.10).
    DroppedStepStillRuns,
    /// What was queued to follow a skipped step still happens (CR 614.10a).
    QueueAfterSkippedStepRuns,
    /// A phase whose last step is skipped never ends, so what was added after it is lost (CR 500.8).
    PhaseWithoutItsLastStepNeverEnds,
    /// The action a skip puts in place of a step begins that step (CR 614.10b).
    InsteadActionBeginsSkippedStep,
    /// A draw that finds no card meets no replacement (CR 614.11).
    CardlessDrawUnreplaced,
    /// A replacement of noncombat damage also changes combat damage, the
    /// qualifier is not read (CR 120.2b, 614.1a).
    NoncombatQualifierIgnored,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EntersTappedOnlyFromStack, "enters-tapped-only-from-stack"),
    (M::LoadedRunsLoseAppliedSets, "loaded-runs-lose-applied-sets"),
    (M::DrawOfNoneProposesOne, "draw-of-none-proposes-one"),
    (M::ZeroDamageProposed, "zero-damage-proposed"),
    (M::RegenerationKeepsDestruction, "regeneration-keeps-destruction"),
    (M::DroppedStepStillRuns, "dropped-step-still-runs"),
    (M::QueueAfterSkippedStepRuns, "queue-after-skipped-step-runs"),
    (M::PhaseWithoutItsLastStepNeverEnds, "phase-without-its-last-step-never-ends"),
    (M::InsteadActionBeginsSkippedStep, "instead-action-begins-skipped-step"),
    (M::CardlessDrawUnreplaced, "cardless-draw-unreplaced"),
    (M::NoncombatQualifierIgnored, "noncombat-qualifier-ignored"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EntersTappedOnlyFromStack,
        &["614.1d"],
        &["a-card-put-from-a-hand-onto-the-battlefield-enters-tapped"],
    ),
    (
        M::LoadedRunsLoseAppliedSets,
        &["614.5"],
        &["three-draw-replacements-apply-once-each"],
    ),
    (
        M::DrawOfNoneProposesOne,
        &["614.7"],
        &["a-replacement-of-an-event-that-never-happens-does-nothing"],
    ),
    (
        M::ZeroDamageProposed,
        &["614.7a"],
        &["zero-damage-fires-no-damage-trigger"],
    ),
    (
        M::RegenerationKeepsDestruction,
        &["614.8"],
        &[
            "a-regenerated-creature-never-leaves-the-battlefield",
            "regeneration-does-not-replace-an-exile",
        ],
    ),
    (M::DroppedStepStillRuns, &["614.10"], &["skip-untap-step"]),
    (
        M::QueueAfterSkippedStepRuns,
        &["614.10a"],
        &["a-step-queued-after-a-skipped-step-never-happens"],
    ),
    (
        M::PhaseWithoutItsLastStepNeverEnds,
        &["500.8"],
        &[
            "a-phase-added-after-the-beginning-phase-runs-though-the-draw-step-is-skipped",
            "a-phase-added-after-the-beginning-phase-runs-though-an-enchantment-skips-the-draw-step",
        ],
    ),
    (
        M::InsteadActionBeginsSkippedStep,
        &["614.10b"],
        &["skip-step-gain-instead"],
    ),
    (
        M::CardlessDrawUnreplaced,
        &["614.11"],
        &["a-draw-replacement-applies-with-no-cards-in-the-library"],
    ),
    (
        M::NoncombatQualifierIgnored,
        &["614.1a"],
        &["a-real-plus-one-for-noncombat-damage-leaves-combat-damage"],
    ),
];
