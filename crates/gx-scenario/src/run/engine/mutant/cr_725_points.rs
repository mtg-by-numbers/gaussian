// group: Cr725Points + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_725_points`: engine points for
//! ending the turn and ending the combat phase (CR 725.1, 725.2) that only a
//! store-rewriting or card-rewriting wrong engine still proved (#6230). Each
//! variant turns on one `gx_state::mutant` point, a wrong branch where the
//! rule is carried out: the `END_TURN` and `END_COMBAT` ops of `gx-core::exec`
//! (the op itself, the phase check, the waiting triggers, the stack's
//! destination) and the ending process of `gx-core::control::turn_end` (the
//! state-based action check, the waiting triggers, the skipped steps). A
//! variant that replaces a fixture of the same mistake keeps that fixture's
//! name and rows. Compiled in a debug build only.

#![allow(clippy::enum_variant_names)]

group! {
    Cr725Points;
    /// `END_TURN` does nothing (CR 725.1).
    EndTurnDoesNothing,
    /// Ending the turn keeps triggers that were waiting to be put on the stack
    /// (CR 725.1a).
    EndTurnKeepsWaitingTriggers,
    /// Ending the turn puts stack spells in the graveyard instead of exile
    /// (CR 725.1b).
    EndTurnLeavesStackInGraveyard,
    /// Ending the turn checks no state-based action before cleanup
    /// (CR 725.1c).
    EndTurnSkipsSba,
    /// Ending the turn does not skip straight to cleanup: the end step
    /// happens, with priority (CR 725.1d).
    EndTurnDoesNotSkipToCleanup,
    /// Ending the turn still begins the end step, without priority, so "at
    /// the beginning of the end step" abilities trigger (CR 725.1e).
    EndTurnTriggersEndStep,
    /// Triggers waiting as the turn ends are dropped, so the cleanup step
    /// stays quiet (CR 725.1f).
    EndTurnKeepsCleanupQuiet,
    /// `END_COMBAT` inside combat does nothing (CR 725.2).
    EndCombatDoesNothing,
    /// Ending combat keeps triggers that were waiting to be put on the stack
    /// (CR 725.2a).
    EndCombatKeepsWaitingTriggers,
    /// Ending combat puts stack spells in the graveyard instead of exile
    /// (CR 725.2b).
    EndCombatLeavesStackInGraveyard,
    /// The state-based action check while combat ends gives priority, and the
    /// combat phase goes on (CR 725.2c).
    EndCombatCheckGivesPriority,
    /// Ending combat does not skip to the next phase: the end of combat step
    /// happens, with priority (CR 725.2d).
    EndCombatKeepsCombat,
    /// Ending combat still begins the end of combat step, without priority,
    /// so "at end of combat" abilities trigger (CR 725.2e).
    EndCombatTriggersEndOfCombat,
    /// Triggers waiting as combat ends are dropped before the next phase
    /// (CR 725.2f).
    EndCombatDropsNewTriggers,
    /// Ending the combat phase outside combat ends the phase it is in
    /// (CR 725.2g).
    EndCombatInMainEndsIt,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EndTurnDoesNothing, "end-turn-does-nothing"),
    (M::EndTurnKeepsWaitingTriggers, "end-turn-keeps-waiting-triggers"),
    (M::EndTurnLeavesStackInGraveyard, "end-turn-leaves-stack-in-graveyard"),
    (M::EndTurnSkipsSba, "end-turn-skips-sba"),
    (M::EndTurnDoesNotSkipToCleanup, "end-turn-does-not-skip-to-cleanup"),
    (M::EndTurnTriggersEndStep, "end-turn-triggers-end-step"),
    (M::EndTurnKeepsCleanupQuiet, "end-turn-keeps-cleanup-quiet"),
    (M::EndCombatDoesNothing, "end-combat-does-nothing"),
    (M::EndCombatKeepsWaitingTriggers, "end-combat-keeps-waiting-triggers"),
    (M::EndCombatLeavesStackInGraveyard, "end-combat-leaves-stack-in-graveyard"),
    (M::EndCombatCheckGivesPriority, "end-combat-check-gives-priority"),
    (M::EndCombatKeepsCombat, "end-combat-keeps-combat"),
    (M::EndCombatTriggersEndOfCombat, "end-combat-triggers-end-of-combat"),
    (M::EndCombatDropsNewTriggers, "end-combat-drops-new-triggers"),
    (M::EndCombatInMainEndsIt, "end-combat-in-main-ends-it"),
];

/// The rule-wide engine points, each with the CR ids whose scenarios must
/// fail on it (the rows of the fixtures they replace).
pub const ALL: &[(M, &[&str])] = &[
    (M::EndTurnDoesNothing, &["725.1"]),
    (M::EndTurnKeepsWaitingTriggers, &["725.1a"]),
    (M::EndTurnLeavesStackInGraveyard, &["725.1b"]),
    (M::EndTurnSkipsSba, &["725.1c"]),
    (M::EndTurnDoesNotSkipToCleanup, &["725.1d"]),
    (M::EndTurnTriggersEndStep, &["725.1e"]),
    (M::EndTurnKeepsCleanupQuiet, &["725.1f"]),
    (M::EndCombatDoesNothing, &["725.2"]),
    (M::EndCombatKeepsWaitingTriggers, &["725.2a"]),
    (M::EndCombatLeavesStackInGraveyard, &["725.2b"]),
    (M::EndCombatKeepsCombat, &["725.2d"]),
    (M::EndCombatTriggersEndOfCombat, &["725.2e"]),
    (M::EndCombatDropsNewTriggers, &["725.2f"]),
    (M::EndCombatInMainEndsIt, &["725.2g"]),
];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::EndCombatCheckGivesPriority,
    &["725.2c"],
    &["ending-combat-checks-sbas-and-puts-new-triggers-in-main2"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EndTurnDoesNothing, "gx-core::exec"),
    (M::EndTurnKeepsWaitingTriggers, "gx-core::exec"),
    (M::EndTurnLeavesStackInGraveyard, "gx-core::exec"),
    (M::EndTurnSkipsSba, "gx-core::control::turn_end"),
    (M::EndTurnDoesNotSkipToCleanup, "gx-core::control::turn_end"),
    (M::EndTurnTriggersEndStep, "gx-core::control::turn_end"),
    (M::EndTurnKeepsCleanupQuiet, "gx-core::control::turn_end"),
    (M::EndCombatDoesNothing, "gx-core::exec"),
    (M::EndCombatKeepsWaitingTriggers, "gx-core::exec"),
    (M::EndCombatLeavesStackInGraveyard, "gx-core::exec"),
    (M::EndCombatCheckGivesPriority, "gx-core::control::turn_end"),
    (M::EndCombatKeepsCombat, "gx-core::control::turn_end"),
    (M::EndCombatTriggersEndOfCombat, "gx-core::control::turn_end"),
    (M::EndCombatDropsNewTriggers, "gx-core::control::turn_end"),
    (M::EndCombatInMainEndsIt, "gx-core::exec"),
];
