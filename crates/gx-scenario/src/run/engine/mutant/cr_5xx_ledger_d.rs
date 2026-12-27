// group: Cr5xxLedgerD + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_5xx_ledger_d`: a wrong engine of its own
//! for ids of sections 506 to 510 whose only kill belonged to a neighbour id
//! (#4806). Each of those rows names exactly one id. Engine points sit in `gx-core`
//! behind `gx_state::mutant::on("name")` (debug builds only). All use the scenarios' own made-up cards:
//! no real card is the point of a combat step rule.

group! {
    Cr5xxLedgerD;
    /// A creature that is also a battle is made a blocker (CR 506.3g).
    BattleCreatureBlocks,
    /// The beginning of combat step gives priority to the next seat (CR 507.2).
    BeginCombatPriorityToNext,
    /// Attack triggers go on the stack only after the active seat had priority
    /// (CR 508.2b).
    AttackTriggersAfterPriority,
    /// An unblocked attacker's damage goes to its own controller (CR 510.1b).
    UnblockedHitsController,
    /// The second combat damage step of a combat with a first striker runs in
    /// the additional combat phase that waits, not in this one (CR 510.4, 500.8).
    AddedStepJoinsTheWaitingPhase,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::BattleCreatureBlocks, "battle-creature-blocks"),
    (M::BeginCombatPriorityToNext, "begin-combat-priority-to-next"),
    (M::AttackTriggersAfterPriority, "attack-triggers-after-priority"),
    (M::UnblockedHitsController, "unblocked-hits-its-controller"),
    (M::AddedStepJoinsTheWaitingPhase, "added-step-joins-the-waiting-phase"),
];

/// No row is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its one CR id and the scenario stems it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::BattleCreatureBlocks,
        &["506.3g"],
        &["a-creature-battle-never-enters-attacking-or-blocking"],
    ),
    (M::BeginCombatPriorityToNext, &["507.2"], &["a-combat-gives-priority-in-every-step"]),
    (
        M::AttackTriggersAfterPriority,
        &["508.2b"],
        &["an-attack-trigger-waits-for-the-declaration"],
    ),
    (
        M::UnblockedHitsController,
        &["510.1b"],
        &["an-unblocked-attacker-hits-the-seat-it-attacks"],
    ),
    (
        M::AddedStepJoinsTheWaitingPhase,
        &["510.4", "500.8"],
        &[
            "a-first-strike-attacker-keeps-the-regular-damage-step-when-a-combat-is-added",
            "a-first-strike-blocker-keeps-the-regular-damage-step-when-a-combat-is-added",
            "two-added-combats-wait-while-a-first-strike-combat-ends",
        ],
    ),
];

/// The module each wrong engine breaks (the rule-map Home column).
pub const HOMES: &[(M, &str)] = &[
    (M::BattleCreatureBlocks, "gx-core::exec"),
    (M::BeginCombatPriorityToNext, "gx-core::control::step"),
    (M::AttackTriggersAfterPriority, "gx-core::control::priority"),
    (M::UnblockedHitsController, "gx-core::control::combat::damage"),
    (M::AddedStepJoinsTheWaitingPhase, "gx-core::control::turn"),
];
