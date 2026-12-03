//! `gx-core::control::trigger::targets`: the targets of a triggered
//! ability, chosen as it is put on the stack (CR 603.3d, 601.2c).
//!
//! Before a pending row is put, [`viable`] asks whether each of its
//! compiled trigger's targets has a legal candidate; when one has none the
//! row is dropped unplaced (603.3d: the ability is removed from the stack,
//! here before it gets there, which leaves the same store). Once put, the
//! `TriggerOrder` frame's pc holds [`BASE`] plus the target being chosen:
//! one `Choose` decision of the ability's controller per target, listing
//! every legal candidate as seats then slots + 16, ascending, written to the
//! stack object by `StackWord` as a spell's are, so `Resolve` rechecks them
//! alike (608.2b). The stack object is the top of the stack throughout (no
//! other object is put while the frame chooses), so the frame stays its
//! header (04 "TriggerOrder").
//!
//! Cost: a row whose ability is a stub or a compiled trigger with no target
//! pays one program lookup at placement; nothing runs per event.

use gx_prog::spell::Trigger;
use gx_state::event::{
    EmitError, Event, EventKind as K, commit_guard, guard, stack_word, undo_guard,
};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause};

use super::super::cast::candidates::{candidates, first_candidate};
use super::super::{Ctx, FrameRef, GameStore, StepError};
use crate::legal::{Sink, arg_of, class, class_of, code};
use crate::target;

/// The frame pc of target 0; target `i` is `BASE + i`.
pub(super) const BASE: u16 = 0x100;
/// A target code's operand: seat `s` is `s`, slot `i` is `i + 16`.
const SLOT_BASE: u32 = 16;

/// The compiled trigger of a pending row's or stack object's `ability`
/// routine (a delayed or reflexive record has none).
pub(super) fn trigger_of<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
    ability: u16,
) -> Option<Trigger<'p>> {
    let prog = cx.env.derive.prog;
    (ability & gx_view::trig_index::ABILITY_RECORD == 0)
        .then(|| prog.trigger_by_routine(ability))
        .flatten()
}

/// Whether every target of the trigger with routine `ability` has a legal
/// candidate for `by` (CR 603.3d); true for a trigger with none.
pub(super) fn viable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ability: u16,
    by: (u8, u32),
) -> Result<bool, StepError> {
    let Some(t) = trigger_of(cx, ability) else {
        return Ok(true);
    };
    for spec in t.effect.targets {
        if first_candidate(cx, spec, u16::MAX, by)?.is_none() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The top stack object, its controller (with its source, CR 113.7) and
/// its trigger's targets.
fn top<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
) -> Option<(ObjRef, (u8, u32), Trigger<'p>)> {
    let (o, by, ability) = {
        let r = cx.g.regions();
        let slot = *zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).first()?;
        let s = r.slots.get(usize::from(slot))?;
        let o = ObjRef {
            slot,
            incarnation: s.incarnation,
        };
        (o, (s.controller(), s.stack_source), s.stack_ability)
    };
    Some((o, by, trigger_of(cx, ability)?))
}

/// What the target stage at a frame pc is to do next.
pub(super) enum Stage {
    /// No target is left to choose.
    Done,
    /// Seat `.0` chooses the target at the cursor, which has a legal candidate.
    Ask(u8),
    /// The target at the cursor lost every candidate: the ability was
    /// removed from the stack (CR 603.3d), the frame is back at ordering.
    Removed,
}

/// The stage the frame at `pc` is at. A target at the cursor with no legal
/// candidate (its only candidates left the game with a seat, CR 800.4a)
/// removes the ability from the stack, and with it the run of targets it
/// holds (CR 603.3d, 608.2n); a decision is never posed with no action.
/// One candidate test per entry to a target stage, never per priority.
pub(super) fn stage<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Stage, StepError> {
    let pc = f.pc;
    let Some(i) = pc.checked_sub(BASE) else {
        return Ok(Stage::Done);
    };
    let Some((o, by, t)) = top(cx) else {
        return Ok(Stage::Done);
    };
    let n = t.effect.targets.len().min(8) as u16;
    let Some(spec) = t.effect.targets.get(usize::from(i)).filter(|_| i < n) else {
        crate::trigger::keyword::ward_on_targets(cx, o, by.0)?;
        return Ok(Stage::Done);
    };
    if first_candidate(cx, spec, o.slot, by)?.is_some() {
        return Ok(Stage::Ask(by.0));
    }
    // The pop and the pc reset are all or nothing (D4), as `put`'s rows are
    // (REVIEW-main-c078104 F27 (c)): a stall between them under an open mark
    // would leave this stage reading the ability below. Rare path, so the
    // savepoint is taken always.
    let m = guard::<J, L, G>(cx.g, cx.log).map_err(super::super::stall)?;
    if let Err(e) = remove(cx, f, o) {
        undo_guard::<J, L, G>(cx.g, cx.d, cx.log, m)?;
        return Err(e);
    }
    commit_guard::<J, L, G>(cx.g, cx.log, m).map_err(|e| StepError::from(EmitError::Mark(e)))?;
    Ok(Stage::Removed)
}

/// `PopStack` of the ability `o`, then the frame back to ordering.
fn remove<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> Result<(), StepError> {
    let b = cx.batch()?;
    let pop = Event::new(K::PopStack, b)
        .with_a(o.to_u32())
        .with_cause(Cause::Resolve as u8);
    cx.emit_with(&pop, &[])?;
    cx.set_pc(f.at, 0)
}

/// The target decision's list: every legal candidate for the target at the
/// frame's cursor. A view-pool capacity stall is returned, so `step` and
/// `apply` count it (D5).
pub(super) fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let Some(i) = f.pc.checked_sub(BASE) else {
        return Ok(());
    };
    let Some((o, by, t)) = top(cx) else {
        return Ok(());
    };
    if let Some(spec) = t.effect.targets.get(usize::from(i)) {
        candidates(cx, spec, o.slot, by, |c| {
            sink.push(code(class::CHOOSE, c));
            true
        })?;
    }
    Ok(())
}

/// Answers a target decision: the target is checked against the stack
/// object's colours and types (CR 702.16b, 702.11d, following LKI when the
/// source has left), written to the stack object by `StackWord`, and the
/// cursor moves on (CR 603.3d, 601.2c).
pub(super) fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    let i = f.pc.checked_sub(BASE).ok_or(StepError::OutOfRange)?;
    let (o, by, t) = top(cx).ok_or(StepError::OutOfRange)?;
    let spec = t
        .effect
        .targets
        .get(usize::from(i))
        .copied()
        .ok_or(StepError::OutOfRange)?;
    let n = t.effect.targets.len().min(8) as u8;
    let a = arg_of(action);
    if class_of(action) != class::CHOOSE || (a < SLOT_BASE && a >= cx.seats() as u32) {
        return Err(StepError::OutOfRange);
    }
    let v = if a < SLOT_BASE {
        a
    } else {
        let slot = (a - SLOT_BASE) as usize;
        let inc =
            cx.g.regions()
                .slots
                .get(slot)
                .map(|s| s.incarnation)
                .ok_or(StepError::OutOfRange)?;
        ObjRef {
            slot: slot as u16,
            incarnation: inc,
        }
        .to_u32()
    };
    // CR 115.5: never the ability itself.
    // CR 702.16b, 702.11d: the stack object's colours and types
    // (follows the ability's source live or via LKI; REVIEW-main-f7b03ba F1).
    let colours = target::stack_colours(cx, o.to_u32())?;
    if v == o.to_u32() || !target::legal_from(cx, &spec, v, by, colours, o.to_u32())? {
        return Err(StepError::OutOfRange);
    }
    let b = cx.batch()?;
    let ev = Event::new(K::StackWord, b)
        .with_a(o.to_u32())
        .with_b(v)
        .with_c(stack_word::c(stack_word::TARGETS, i as u8, n));
    cx.emit_with(&ev, &[])?;
    cx.set_pc(f.at, f.pc + 1)
}
