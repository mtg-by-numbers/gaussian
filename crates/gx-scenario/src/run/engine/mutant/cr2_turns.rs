//! `gx-scenario::run::engine::mutant::cr2_turns`: the wrong engines of the
//! wave-2 `turns` lane (extra turns, steps and phases, skips, entering and
//! leaving combat). Each breaks the turn plan or the combat rows right after
//! the action that wrote them. Only this group's hooks run while one of its
//! mutations is active. A fixture, never a game.

use super::super::{Game, Layout};
use super::Before;
use crate::run::Refusal;
use gx_prog::op::Opcode;
use gx_state::event::emit::{combat_at, combat_flag, combat_role};
use gx_state::event::Event;
use std::any::Any;

group! {
    Cr2Turns;
    /// An extra turn is taken oldest first, not newest first (CR 500.7).
    ExtraTurnOldestFirst,
    /// An extra turn is never added (CR 500.7).
    ExtraTurnLost,
    /// An added step never happens (CR 500.9).
    AddedStepLost,
    /// A skipped step still happens (CR 500.11).
    SkipForgotten,
    /// "At end of combat" abilities trigger as the second main phase begins
    /// (CR 511.2).
    EndCombatTriggerLate,
    /// "At the beginning of the end step" abilities trigger in cleanup (CR 513.1).
    EndStepTriggerLate,
    /// An extra main phase added before combat counts as a precombat main
    /// phase: its "at the beginning of your precombat main phase" abilities
    /// trigger (CR 505.1a).
    ExtraMainIsPrecombat,
    /// A step granted on another seat's turn is added anyway (CR 500.10a).
    GrantOnOthersTurn,
    /// Ending combat skips the state-based action check (CR 725.2c).
    EndCombatSkipsSba,
    /// A creature put onto the block fires "whenever it blocks" triggers (CR 509.4).
    EnteredBlockerTriggers,
    /// The first main phase reads as the second and the second as the first:
    /// "precombat" and "postcombat" main phase triggers swap (CR 505.1b).
    MainPhasesSwapped,
    /// "At the beginning of the upkeep of enchanted creature's controller"
    /// triggers on its own controller's upkeep instead (CR 303.4, 603.2).
    HostUpkeepIsYours,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::ExtraTurnOldestFirst, &["500.7"]),
    (M::ExtraTurnLost, &["500.7"]),
    (M::AddedStepLost, &["500.8", "500.9", "500.10"]),
    (M::SkipForgotten, &["500.11", "614.10a"]),
    (M::SkipForgotten, &["702.26m"]),
    (M::ExtraMainIsPrecombat, &["505.1a"]),
    (M::GrantOnOthersTurn, &["500.10a"]),
    (M::EndCombatTriggerLate, &["511.2"]),
    (M::EndStepTriggerLate, &["513.1a", "513.2"]),
    (M::EndCombatSkipsSba, &["725.2c"]),
    (M::EnteredBlockerTriggers, &["509.4"]),
];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::HostUpkeepIsYours,
        &["503.1a"],
        &["an-auras-upkeep-trigger-follows-the-enchanted-permanents-controller"],
    ),
    // It swaps two trigger words, so only a board that writes them can tell.
    (
        M::MainPhasesSwapped,
        &["505.1b"],
        &["the-second-main-phase-is-postcombat"],
    ),
];

/// What the mutation saw before an action: the stack's size.
struct Saved {
    stack: usize,
    extra: u8,
    /// The action is the `ADD_STEP` op itself (written as an `op` verb).
    adds: bool,
}

impl super::hooks::Hooks for M {
    fn before<G: Layout>(
        self,
        g: &mut Game<G>,
        code: Option<Opcode>,
        _regs: &[u32; 8],
    ) -> Option<Box<dyn Any>> {
        let adds = code == Some(Opcode::AddStep);
        let z = gx_state::zone::stack(g.n());
        let r = g.g.regions();
        let stack = gx_state::zone::header_of(r.index, z).map_or(0, |h| r.zones[h].len as usize);
        let extra = r.turn_plan.n_extra();
        Some(Box::new(Saved { stack, extra, adds }))
    }

    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &Before,
        saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        let saved = saved.and_then(|s| s.downcast_ref::<Saved>());
        let was = saved.map_or(0, |s| s.stack);
        let extra = saved.map_or(0, |s| s.extra);
        let adds = saved.is_some_and(|s| s.adds);
        let z = gx_state::zone::stack(g.n());
        let p = g.g.regions();
        let now = gx_state::zone::header_of(p.index, z).map_or(0, |h| p.zones[h].len as usize);
        let plan = &mut *p.turn_plan;
        match self {
            M::ExtraTurnOldestFirst => {
                let n = plan.n_extra() as usize;
                // Once, in the action that queued the turn: the newest goes last.
                if n >= 2 && n > extra as usize {
                    plan.extra_turns[..2 * n].rotate_left(2);
                }
            }
            M::ExtraTurnLost => {
                plan.extra_turns = [0; 16];
                plan.set_n_extra(0);
            }
            M::AddedStepLost => {
                plan.inserted = [0; 16];
                plan.set_n_ins(0);
            }
            M::SkipForgotten => {
                for s in &mut plan.skips {
                    *s &= 1 << 15;
                }
                drop_step_skip_shields(g)?;
            }
            M::GrantOnOthersTurn => {
                // A resolution happened and nothing was added: add it, as an
                // effect that ignores whose turn it is would.
                if (was > now || adds) && plan.n_ins() == 0 {
                    plan.inserted[0] = 1;
                    plan.inserted[1] = 2;
                    plan.set_n_ins(1);
                }
            }
            M::ExtraMainIsPrecombat => {
                // A postcombat main step reached before any combat phase this
                // turn is an added main phase.
                let cursor = p.turn_plan.cursor;
                let combats = p.combat.get(combat_at::PHASE_IX).copied().unwrap_or(0);
                if b.decided && cursor == 9 && b.cursor != 9 && combats == 0 {
                    let seat = p.turn_plan.active;
                    g.emit(Event::gain_life(0, seat, 1, 0))?;
                }
            }
            M::EnteredBlockerTriggers if was > now => {
                trigger_entered_blockers(g)?;
            }
            // Handled in `program::cr2_turns`.
            _ => {}
        }
        Ok(())
    }
}

/// Emits life gain for each entered blocker's controller, simulating a block
/// trigger firing on an entered blocker (breaks CR 509.4).
fn trigger_entered_blockers<G: Layout>(g: &mut Game<G>) -> Result<(), Refusal> {
    use gx_state::store::ObjRef;
    let seats: Vec<u8> = {
        let r = g.g.regions();
        r.combatants
            .iter()
            .filter(|c| {
                c.obj != 0
                    && c.flags & combat_role::MASK == combat_role::BLOCKER
                    && c.flags & combat_flag::ENTERED != 0
            })
            .filter_map(|c| {
                let si = usize::from(ObjRef::from_u32(c.obj).slot);
                r.slots.get(si).map(|s| s.controller())
            })
            .collect()
    };
    for seat in seats {
        g.emit(Event::gain_life(0, seat, 10, 0))?;
    }
    Ok(())
}


/// Frees every live one-shot step-skip shield row so `SkipForgotten` and
/// `SkipIgnored` drop shield-backed step skips too (CR 500.11, 614.10).
pub(super) fn drop_step_skip_shields<G: Layout>(g: &mut Game<G>) -> Result<(), Refusal> {
    let rows: Vec<u32> = {
        let r = g.g.regions();
        r.shields
            .iter()
            .enumerate()
            .filter_map(|(k, sh)| {
                let free = r
                    .shields_free
                    .get(k / 32)
                    .is_none_or(|w| w & (1 << (k % 32)) != 0);
                (!free && gx_view::repl_index::skip_step::shield_step(sh.rider).is_some())
                    .then_some(k as u32)
            })
            .collect()
    };
    for k in rows {
        g.emit(Event::new(gx_state::event::EventKind::ShieldEnd, 0).with_c(k))?;
    }
    Ok(())
}
