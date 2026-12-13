// group: Cr5xxLedgerD + HOMES + SCOPED + POINTS + PLAN
//! `gx-scenario::run::engine::mutant::cr_5xx_ledger_d`: a wrong engine of its own
//! for ids of sections 506 to 510 whose only kill belonged to a neighbour id
//! (#4806). Each row names exactly one id. Engine points sit in `gx-core`
//! behind `gx_state::mutant::on("name")` (debug builds only); the hook row
//! breaks the store after the action. All use the scenarios' own made-up cards:
//! no real card is the point of a combat step rule.

use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::zone::status;

/// `dsl::STEPS` index of the declare blockers step.
const BLOCKERS: u8 = 6;

group! {
    Cr5xxLedgerD;
    /// A creature put onto the attack in the declare blockers step is never
    /// an attacking creature (CR 506.3d).
    EntersAfterBlocksNotAttacking,
    /// A creature that is also a battle is made a blocker (CR 506.3g).
    BattleCreatureBlocks,
    /// The beginning of combat step gives priority to the next seat (CR 507.2).
    BeginCombatPriorityToNext,
    /// Attack triggers go on the stack only after the active seat had priority
    /// (CR 508.2b).
    AttackTriggersAfterPriority,
    /// An unblocked attacker's damage goes to its own controller (CR 510.1b).
    UnblockedHitsController,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::BattleCreatureBlocks, "battle-creature-blocks"),
    (M::BeginCombatPriorityToNext, "begin-combat-priority-to-next"),
    (M::AttackTriggersAfterPriority, "attack-triggers-after-priority"),
    (M::UnblockedHitsController, "unblocked-hits-its-controller"),
];

/// No row is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its one CR id and the scenario stems it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EntersAfterBlocksNotAttacking,
        &["506.3d"],
        &["a-creature-put-onto-the-attack-after-blocks-is-unblocked"],
    ),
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
];

/// The module each wrong engine breaks (the rule-map Home column).
pub const HOMES: &[(M, &str)] = &[
    (M::EntersAfterBlocksNotAttacking, "gx-core::exec"),
    (M::BattleCreatureBlocks, "gx-core::exec"),
    (M::BeginCombatPriorityToNext, "gx-core::control::step"),
    (M::AttackTriggersAfterPriority, "gx-core::control::priority"),
    (M::UnblockedHitsController, "gx-core::control::combat::damage"),
];

/// The `after` hook reads the slots as they were.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(true, false, false)
}

impl super::hooks::Hooks for M {
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &super::Before,
        _saved: Option<&dyn std::any::Any>,
    ) -> Result<(), Refusal> {
        if self != M::EntersAfterBlocksNotAttacking
            || g.g.regions().turn_plan.cursor != BLOCKERS
        {
            return Ok(());
        }
        for (i, old) in b.slots.iter().enumerate() {
            let Some(now) = g.g.regions().slots.get(i).copied() else {
                continue;
            };
            if old.status & status::ATTACKING == 0 && now.status & status::ATTACKING != 0 {
                g.write_slot(i, |s| s.status &= !status::ATTACKING);
            }
        }
        Ok(())
    }
}
