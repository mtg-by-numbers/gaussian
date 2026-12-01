//! Ending the turn or the combat phase mid-step (CR 725.1, 725.2).
//!
//! `END_TURN` and `END_COMBAT` (inside combat) drop pending triggers (725.1a,
//! 725.2a), exile the stack including the resolving object (725.1b, 725.2b),
//! and set a pending-end mark in the spare bit 15 of `TurnPlan.skips[0]`
//! (end turn, `SkipNext` kind 5) or `TurnPlan.skips[1]` (end combat,
//! `SkipNext` kind 6). `TurnPlan` sits in the same cache line as `Control`,
//! so [`ending`] is one load and bit test on every priority pass.
//!
//! Control-stack flow once the mark is set:
//! 1. `Resolve` skips its leave-stack move and `PriorityTo` and pops.
//! 2. `Priority` asks [`ending`]; while set, [`finish_priority`] runs CR
//!    725.1c / 725.2c's SBA loop (no triggers put, no priority) and pops.
//! 3. `Step::end` runs [`combat_ends`] (removing all combatants from combat
//!    and ending "until end of combat" effects in any combat step; 725.1d,
//!    725.2d), empties pools, emits `StepEnd`, and either begins a new
//!    cleanup step if `END_TURN` ran during cleanup ([`repeat_cleanup`],
//!    725.1d) or pops to `Turn`.
//! 4. `Turn` calls [`advance_turn`], which clears the mark and jumps
//!    straight to `CLEANUP` (725.1d, 725.1e) or to the phase after combat,
//!    usually `MAIN2` (725.2d, 725.2e). Triggers that triggered during the
//!    process wait in `pending` and go on the stack in cleanup (725.1f,
//!    514.3a) or the following phase (725.2f).

use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::step::{self, flag as step_flag, id, phase, phase_of};
use super::turn::{ENTRY, Pos};
use super::{Ctx, Flow, FrameRef, GameStore, StepError};

/// Spare bit 15 of `TurnPlan.skips[0]` (end turn) and `skips[1]` (end combat).
pub const END_BIT: u16 = 1 << 15;
/// `SkipNext` operand `c` that sets (or with `flags` bit 0, clears) the pending
/// end-turn mark (CR 725.1).
pub const END_TURN: u8 = 5;
/// `SkipNext` operand `c` that sets (or with `flags` bit 0, clears) the pending
/// end-combat mark (CR 725.2).
pub const END_COMBAT: u8 = 6;

/// Whether the turn or the combat phase is being ended (CR 725.1, 725.2).
/// Hot path: called on every `Priority::run` pass; reads `TurnPlan.skips[0..2]`
/// (adjacent to `Control` in the same cache line) and tests bit 15.
#[inline(always)]
pub(super) fn ending<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    let s = &cx.g.regions().turn_plan.skips;
    (s[0] | s[1]) & END_BIT != 0
}

/// Clears pending-end mark `kind` ([`END_TURN`] or [`END_COMBAT`]) via
/// `SkipNext` with `flags = 1`, so undo marks and the `Full` log record it.
fn clear_mark<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    kind: u8,
) -> Result<(), StepError> {
    let b = cx.batch()?;
    let ev = Event::new(K::SkipNext, b)
        .with_seat(seat)
        .with_c(u32::from(kind))
        .with_flags(1);
    cx.emit_with(&ev, &[])?;
    Ok(())
}

/// CR 725.1c, 725.2c: while ending the turn or combat phase, check
/// state-based actions without giving priority or putting triggers on the
/// stack, then pop the `Priority` frame.
#[cold]
#[inline(never)]
pub(super) fn finish_priority<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<Flow, StepError> {
    if let Some(flow) = super::priority::sba_hook(cx)? {
        return Ok(flow);
    }
    cx.pop()?;
    Ok(Flow::Continue)
}

/// Whether `Step::end` of `step` ends the combat phase (CR 511.3, 725.1d,
/// 725.2d): normal end of combat, or any combat step ending early.
#[inline(always)]
pub(super) fn combat_ends<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    step: u8,
) -> bool {
    step == id::END_COMBAT || (phase_of(step) == phase::COMBAT && ending(cx))
}

/// Whether `Step::end` of `step` repeats the cleanup step (CR 514.3a, 725.1d):
/// a cleanup that gave priority, or one ended by `END_TURN` (clearing the
/// pending end-turn mark so the new cleanup step runs normally).
pub(super) fn repeat_cleanup<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    step: u8,
    fl: u8,
) -> Result<bool, StepError> {
    if step != id::CLEANUP {
        return Ok(false);
    }
    let end_turn = cx.g.regions().turn_plan.skips[0] & END_BIT != 0;
    if end_turn {
        let seat = step::active(cx.g);
        clear_mark(cx, seat, END_TURN)?;
        return Ok(true);
    }
    Ok(fl & step_flag::REPEAT != 0)
}

/// Consumes the pending-end mark when `Turn` regains control (CR 725.1d,
/// 725.1e, 725.2d, 725.2e): clears the mark, skips intervening steps and
/// phases, and either pushes `CLEANUP` (`END_TURN`) or positions the turn
/// plan at the phase after combat (`END_COMBAT`, usually `MAIN2`).
#[cold]
#[inline(never)]
pub(super) fn advance_turn<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    old: Pos,
    seat: u8,
) -> Result<Flow, StepError> {
    let (end_turn, end_combat, n_ins, inserted) = {
        let t = &*cx.g.regions().turn_plan;
        (
            t.skips[0] & END_BIT != 0,
            t.skips[1] & END_BIT != 0,
            t.n_ins().min(8),
            t.inserted,
        )
    };
    if end_turn {
        clear_mark(cx, seat, END_TURN)?;
    }
    if end_combat {
        clear_mark(cx, seat, END_COMBAT)?;
    }
    if end_turn {
        let mask = if n_ins >= 8 { 0xFF } else { (1u8 << n_ins) - 1 };
        let pos = Pos {
            base: step::BASE.len() as u8,
            last: id::CLEANUP,
            done: old.done | mask,
            prog: 0,
        };
        super::turn::write_pos(cx, f, old, pos)?;
        step::push(cx, id::CLEANUP, old.last)?;
        return Ok(Flow::Continue);
    }
    let mut pos = old;
    if pos.prog != 0 {
        let e = (pos.prog >> 4).wrapping_sub(1) & 7;
        pos.prog = 0;
        pos.last = ENTRY | e;
    } else {
        // Skip any untaken inserted step that hangs off a combat step itself
        // (inside this combat phase), while keeping any extra phase queued
        // after `PHASE | COMBAT`.
        for e in 0..n_ins {
            let after = inserted.get(2 * usize::from(e) + 1).copied().unwrap_or(0);
            if (id::BEGIN_COMBAT..=id::END_COMBAT).contains(&after) {
                pos.done |= 1 << e;
            }
        }
        pos.base = pos.base.max(id::MAIN2);
        pos.last = id::END_COMBAT;
    }
    super::turn::write_pos(cx, f, old, pos)?;
    Ok(Flow::Continue)
}
