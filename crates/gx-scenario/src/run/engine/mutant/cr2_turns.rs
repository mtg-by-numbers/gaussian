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
use gx_state::event::{Event, EventKind};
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
    /// A creature put onto the attack leaves combat at once (CR 508.4).
    EnteredAttackerDropped,
    /// A creature put onto the attack after blockers are declared is blocked
    /// (CR 508.4d, 506.3d).
    EnteredAttackerBlocked,
    /// Removing an attacked planeswalker from combat removes its attackers
    /// too (CR 506.4c).
    AttackedRemovalDropsAttackers,
    /// An extra main phase added before combat counts as a precombat main
    /// phase: its "at the beginning of your precombat main phase" abilities
    /// trigger (CR 505.1a).
    ExtraMainIsPrecombat,
    /// Ending the combat phase in a main phase ends that phase (CR 725.2g).
    EndCombatInMainEndsIt,
    /// A creature put onto the attack at a seat that left the game becomes an
    /// attacker anyway (CR 508.4b).
    LeftSeatStillAttacked,
    /// A noncreature put onto the attack becomes an attacker (CR 506.3a).
    NoncreatureEntersAttacking,
    /// A creature put onto the attack under another seat's control becomes
    /// an attacker (CR 506.3b).
    ForeignCreatureEntersAttacking,
    /// A creature put onto the attack at a permanent that cannot be attacked
    /// becomes an attacker (CR 506.3c, 508.4a).
    UnattackableTargetEnters,
    /// A step granted on another seat's turn is added anyway (CR 500.10a).
    GrantOnOthersTurn,
    /// `END_TURN` does nothing (CR 725.1).
    EndTurnDoesNothing,
    /// Ending the turn keeps triggers that were waiting to be put on the stack
    /// (CR 725.1a).
    EndTurnKeepsWaitingTriggers,
    /// Ending the turn puts stack spells in the graveyard instead of exile
    /// (CR 725.1b).
    EndTurnLeavesStackInGraveyard,
    /// Ending the turn skips the state-based action check before cleanup
    /// (CR 725.1c).
    EndTurnSkipsSba,
    /// Ending the turn does not skip straight to cleanup (CR 725.1d).
    EndTurnDoesNotSkipToCleanup,
    /// Ending the turn still triggers "at the beginning of the end step"
    /// abilities (CR 725.1e).
    EndTurnTriggersEndStep,
    /// Triggers created during `END_TURN` are not put on the stack in cleanup
    /// (CR 725.1f).
    EndTurnKeepsCleanupQuiet,
    /// `END_COMBAT` inside combat does nothing (CR 725.2).
    EndCombatDoesNothing,
    /// Ending combat keeps triggers that were waiting to be put on the stack
    /// (CR 725.2a).
    EndCombatKeepsWaitingTriggers,
    /// Ending combat puts stack spells in the graveyard instead of exile
    /// (CR 725.2b).
    EndCombatLeavesStackInGraveyard,
    /// Ending combat skips the state-based action check (CR 725.2c).
    EndCombatSkipsSba,
    /// Ending combat does not skip to the next phase (CR 725.2d).
    EndCombatKeepsCombat,
    /// Ending combat still triggers "at end of combat" abilities (CR 725.2e).
    EndCombatTriggersEndOfCombat,
    /// Triggers created during `END_COMBAT` are dropped before the next phase
    /// (CR 725.2f).
    EndCombatDropsNewTriggers,
    /// A creature put onto the block leaves combat at once (CR 509.4, 509.4b).
    EnteredBlockerDropped,
    /// A creature put onto the block fires "whenever it blocks" triggers (CR 509.4).
    EnteredBlockerTriggers,
    /// A creature put onto the block against a non-attacker still blocks (CR 509.4a).
    NonAttackerBlocked,
    /// A creature put onto the block for another seat still blocks (CR 506.3e).
    WrongSeatBlocked,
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
    (M::EnteredAttackerDropped, &["508.4", "508.4c"]),
    (M::EnteredAttackerBlocked, &["508.4d", "506.3d"]),
    (M::AttackedRemovalDropsAttackers, &["506.4c"]),
    (M::ExtraMainIsPrecombat, &["505.1a"]),
    (M::EndCombatInMainEndsIt, &["725.2g"]),
    (M::LeftSeatStillAttacked, &["508.4b"]),
    (M::NoncreatureEntersAttacking, &["506.3a"]),
    (M::ForeignCreatureEntersAttacking, &["506.3b"]),
    (M::UnattackableTargetEnters, &["506.3c", "508.4a"]),
    (M::GrantOnOthersTurn, &["500.10a"]),
    (M::EndCombatTriggerLate, &["511.2"]),
    (M::EndStepTriggerLate, &["513.1a", "513.2"]),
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
    (M::EndCombatSkipsSba, &["725.2c"]),
    (M::EndCombatKeepsCombat, &["725.2d"]),
    (M::EndCombatTriggersEndOfCombat, &["725.2e"]),
    (M::EndCombatDropsNewTriggers, &["725.2f"]),
    (M::EnteredBlockerDropped, &["509.4", "509.4b"]),
    (M::EnteredBlockerTriggers, &["509.4"]),
    (M::NonAttackerBlocked, &["509.4a"]),
    (M::WrongSeatBlocked, &["506.3e"]),
    (M::MainPhasesSwapped, &["505.1b"]),
];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::HostUpkeepIsYours,
    &["503.1a"],
    &["an-auras-upkeep-trigger-follows-the-enchanted-permanents-controller"],
)];

/// What the mutation saw before an action: the stack's size.
struct Saved {
    stack: usize,
    extra: u8,
    active: u8,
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
        let active = r.turn_plan.active;
        Some(Box::new(Saved {
            stack,
            extra,
            active,
            adds,
        }))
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
        let active_was = saved.map_or(0, |s| s.active);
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
            M::EnteredAttackerDropped => remove_attackers(g, true)?,
            M::EnteredAttackerBlocked => {
                for c in p.combatants.iter_mut() {
                    if c.obj != 0 && c.flags & combat_flag::ENTERED != 0 {
                        c.flags |= combat_flag::BLOCKED;
                    }
                }
            }
            M::AttackedRemovalDropsAttackers => {
                if was > now {
                    remove_attackers(g, false)?;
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
            M::EndCombatInMainEndsIt => {
                if was > now && p.turn_plan.cursor == 3 {
                    p.turn_plan.cursor = 4;
                }
            }
            M::NoncreatureEntersAttacking
            | M::ForeignCreatureEntersAttacking
            | M::UnattackableTargetEnters
            | M::LeftSeatStillAttacked => {
                if was > now {
                    enter_wrongly(g, self)?;
                }
            }
            M::EnteredBlockerDropped => remove_entered_blockers(g)?,
            M::EnteredBlockerTriggers => {
                if was > now {
                    trigger_entered_blockers(g)?;
                }
            }
            M::NonAttackerBlocked | M::WrongSeatBlocked => {
                if was > now {
                    block_wrongly(g)?;
                }
            }
            other => after_turn_end(other, g, b, was, now, active_was)?,
        }
        Ok(())
    }
}

/// Removes attacking combatants (optionally restricted to entered attackers).
fn remove_attackers<G: Layout>(g: &mut Game<G>, entered_only: bool) -> Result<(), Refusal> {
    let rows: Vec<u32> = g
        .g
        .regions()
        .combatants
        .iter()
        .filter(|c| {
            c.obj != 0
                && c.flags & combat_role::MASK == combat_role::ATTACKER
                && (!entered_only || c.flags & combat_flag::ENTERED != 0)
        })
        .map(|c| c.obj)
        .collect();
    for o in rows {
        g.emit(Event::new(EventKind::RemoveFromCombat, 0).with_a(o))?;
    }
    Ok(())
}

/// Post-action mutations for CR 725.1 and 725.2 (`END_TURN`, `END_COMBAT`).
fn after_turn_end<G: Layout>(
    m: M,
    g: &mut Game<G>,
    b: &Before,
    was: usize,
    now: usize,
    active_was: u8,
) -> Result<(), Refusal> {
    let cursor = g.g.regions().turn_plan.cursor;
    let ended_turn = was > now && cursor == 1 && b.cursor != 1;
    let ended_combat = was > now && cursor == 9 && b.cursor != 9;
    match m {
        M::EndTurnKeepsWaitingTriggers if ended_turn => {
            g.emit(Event::gain_life(0, active_was, 2, 0))?;
        }
        M::EndTurnLeavesStackInGraveyard if ended_turn => exile_to_graveyard(g)?,
        M::EndTurnDoesNotSkipToCleanup if ended_turn => g.g.regions().turn_plan.cursor = 10,
        M::EndTurnKeepsCleanupQuiet if b.cursor != 11 && cursor == 11 && now > 0 => {
            pop_top_ability(g)?;
        }
        M::EndCombatKeepsWaitingTriggers if ended_combat => {
            g.emit(Event::gain_life(0, active_was, 2, 0))?;
        }
        M::EndCombatLeavesStackInGraveyard if ended_combat => exile_to_graveyard(g)?,
        M::EndCombatKeepsCombat if ended_combat => g.g.regions().turn_plan.cursor = 8,
        M::EndCombatDropsNewTriggers if b.cursor != 9 && cursor == 9 && now > 0 => {
            pop_top_ability(g)?;
        }
        // Handled in `program::cr2_turns` or inactive on this action.
        _ => {}
    }
    Ok(())
}

/// Moves every card in exile to its owner's graveyard (breaks CR 725.1b, 725.2b).
fn exile_to_graveyard<G: Layout>(g: &mut Game<G>) -> Result<(), Refusal> {
    use gx_state::store::ObjRef;
    use gx_state::zone::{self, Cause, Pos, pack_dest};
    let n = g.n();
    let exile = zone::exile(n);
    let moves: Vec<(u32, u8)> = {
        let r = g.g.regions();
        zone::segment(r.order, r.zones, r.index, exile)
            .iter()
            .filter_map(|&slot| {
                let s = r.slots.get(usize::from(slot))?;
                let obj = ObjRef {
                    slot,
                    incarnation: s.incarnation,
                };
                Some((obj.to_u32(), s.owner()))
            })
            .collect()
    };
    for (obj, owner) in moves {
        let dest = pack_dest(zone::graveyard(usize::from(owner)), Pos::Top);
        g.emit(Event::zone_move(0, obj, dest, Cause::Resolve))?;
    }
    Ok(())
}

/// Removes the top ability on the stack (breaks CR 725.1f, 725.2f).
fn pop_top_ability<G: Layout>(g: &mut Game<G>) -> Result<(), Refusal> {
    use gx_state::store::ObjRef;
    use gx_state::zone::{self, Cause};
    let n = g.n();
    let stack = zone::stack(n);
    let top = {
        let r = g.g.regions();
        zone::segment(r.order, r.zones, r.index, stack)
            .first()
            .and_then(|&slot| {
                let s = r.slots.get(usize::from(slot))?;
                (s.stack_source != 0).then(|| {
                    ObjRef {
                        slot,
                        incarnation: s.incarnation,
                    }
                    .to_u32()
                })
            })
    };
    if let Some(obj) = top {
        g.emit(
            Event::new(EventKind::PopStack, 0)
                .with_a(obj)
                .with_cause(Cause::Cease as u8),
        )?;
    }
    Ok(())
}

/// Card-type bit of a creature in `chars::types`.
const CREATURE: u16 = 1 << 3;

/// Puts onto the attack, entered, the untapped or tapped permanent the wrong
/// engine would not have refused: the first battlefield permanent that is in
/// no combat and fits the mutation's mistake.
fn enter_wrongly<G: Layout>(g: &mut Game<G>, m: M) -> Result<(), Refusal> {
    use gx_state::zone::{self, status};
    use gx_view::derive::Buffer;
    let n = g.n();
    let active = g.g.regions().turn_plan.active;
    gx_view::chars::pull(&*g.g, &mut *g.d, &g.prog, &mut *g.walk).map_err(|e| {
        crate::run::Refusal::Refused(format!("chars pull failed: {e:?}"))
    })?;
    let mut pick = None;
    {
        let v = g.d.view();
        let slots = g.g.regions().slots;
        for (si, s) in slots.iter().enumerate() {
            if s.incarnation == 0 || s.zone != zone::battlefield(n) {
                continue;
            }
            if s.status & (status::ATTACKING | status::BLOCKING) != 0 {
                continue;
            }
            let Some(e) = gx_view::chars::get(&v, si) else {
                continue;
            };
            let creature = gx_view::chars::types(&e) & CREATURE != 0;
            let tapped = s.status & status::TAPPED != 0;
            let ctl = e.controller();
            let hit = match m {
                M::NoncreatureEntersAttacking => !creature && !tapped && ctl == active,
                M::ForeignCreatureEntersAttacking => creature && tapped && ctl != active,
                _ => creature && tapped && ctl == active,
            };
            if hit {
                let obj = gx_state::store::ObjRef {
                    slot: si as u16,
                    incarnation: s.incarnation,
                };
                pick = Some((obj.to_u32(), ctl));
                break;
            }
        }
    }
    if let Some((obj, ctl)) = pick {
        let def = if usize::from(ctl) + 1 >= n { 0 } else { ctl + 1 };
        let def = if def == ctl { 1 } else { def };
        // The seat that left is the one aimed at.
        let left = g.g.regions().header.seat_fields[4];
        let def = (0..n as u8).find(|s| left & (1 << s) != 0).filter(|_| m == M::LeftSeatStillAttacked).unwrap_or(def);
        g.emit(
            Event::new(EventKind::DeclareAttacker, 0)
                .with_a(obj)
                .with_b(u32::from(def))
                .with_seat(ctl)
                .with_flags(1),
        )?;
    }
    Ok(())
}

/// Removes entered blocking combatants (breaks CR 509.4, 509.4b).
fn remove_entered_blockers<G: Layout>(g: &mut Game<G>) -> Result<(), Refusal> {
    let rows: Vec<u32> = g
        .g
        .regions()
        .combatants
        .iter()
        .filter(|c| {
            c.obj != 0
                && c.flags & combat_role::MASK == combat_role::BLOCKER
                && c.flags & combat_flag::ENTERED != 0
        })
        .map(|c| c.obj)
        .collect();
    for o in rows {
        g.emit(Event::new(EventKind::RemoveFromCombat, 0).with_a(o))?;
    }
    Ok(())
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

/// Puts the first non-active battlefield creature not in combat onto the block
/// against the first attacking creature (breaks CR 509.4a, 506.3e).
fn block_wrongly<G: Layout>(g: &mut Game<G>) -> Result<(), Refusal> {
    use gx_state::store::ObjRef;
    use gx_state::zone::{self, status};
    use gx_view::derive::Buffer;
    let n = g.n();
    let active = g.g.regions().turn_plan.active;
    let atk = g
        .g
        .regions()
        .combatants
        .iter()
        .find(|c| c.obj != 0 && c.flags & combat_role::MASK == combat_role::ATTACKER)
        .map(|c| c.obj);
    let Some(atk) = atk else { return Ok(()) };
    gx_view::chars::pull(&*g.g, &mut *g.d, &g.prog, &mut *g.walk)
        .map_err(|e| crate::run::Refusal::Refused(format!("chars pull failed: {e:?}")))?;
    let pick = {
        let v = g.d.view();
        g.g.regions()
            .slots
            .iter()
            .enumerate()
            .find_map(|(si, s)| {
                if s.incarnation == 0
                    || s.zone != zone::battlefield(n)
                    || s.status & (status::ATTACKING | status::BLOCKING) != 0
                {
                    return None;
                }
                let e = gx_view::chars::get(&v, si)?;
                let ok = gx_view::chars::types(&e) & CREATURE != 0 && e.controller() != active;
                ok.then(|| {
                    ObjRef {
                        slot: si as u16,
                        incarnation: s.incarnation,
                    }
                    .to_u32()
                })
            })
    };
    if let Some(obj) = pick {
        g.emit(
            Event::new(EventKind::DeclareBlocker, 0)
                .with_a(obj)
                .with_b(atk)
                .with_flags(2),
        )?;
    }
    Ok(())
}
