//! `gx-core::control::trigger::targets`: the mode and the targets of a
//! triggered ability, chosen as it is put on the stack (CR 603.3c, 700.2a,
//! 603.3d, 601.2c).
//!
//! Before a pending row is put, [`viable`] asks whether each of its
//! compiled trigger's targets has a legal candidate — for a modal trigger,
//! whether some mode has one for every target of it (700.2a); when none has,
//! the row is dropped unplaced (603.3d: the ability is removed from the
//! stack, here before it gets there, which leaves the same store). Once put,
//! the `TriggerOrder` frame's pc holds [`MODE_PC`] for a modal trigger's mode
//! choice, then [`BASE`] plus the target being chosen: one `Choose` decision
//! of the ability's controller per choice, listing every legal candidate as
//! seats then slots + 16, ascending, written to the stack object by
//! `StackWord` as a spell's are, so `Resolve` rechecks them alike (608.2b).
//! Only the chosen mode's targets are chosen (700.2c); the mode itself is the
//! [`MODE_TAG`] word in the ability's `choices` run, which `Opcode::Mode`
//! reads back (`cast::mode_of`), beside its event-group word and any
//! source-LKI snapshot there (D-ARCH1). The stack object is the top of the
//! stack throughout (no other object is put while the frame chooses), so the
//! frame stays its header (04 "TriggerOrder").
//!
//! A run word's place and picks (an "any number of target" word, or one whose number is
//! read from the game, past the eight places) go through [`super::run`] (#4344).
//!
//! Cost: a row whose ability is a stub or a compiled trigger with no target
//! and no mode pays one program lookup at placement; nothing runs per event.

use gx_prog::spell::Spell;
use gx_prog::spell::Trigger;
use gx_state::event::emit::{MODE_TAG, ability_tag_word};
use gx_state::event::{
    EmitError, Event, EventKind as K, commit_guard, guard, stack_word, undo_guard,
};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause};

use super::super::cast::candidates::feasible::joint;
use super::super::cast::candidates::{first_candidate, listed, upto};
use super::super::cast::modes;
use super::{Ctx, FrameRef, GameStore, StepError};
use crate::legal::{Sink, arg_of, class, class_of, code};
use crate::target;

/// The frame pc of target 0; target `i` is `BASE + i`.
pub(crate) const BASE: u16 = 0x100;
/// The frame pc of a divided trigger's share for target 0 (CR 603.3d, 601.2d);
/// target `i`'s share is `DIVIDE_BASE + i`, above [`BASE`] so no target pc moves.
pub(crate) const DIVIDE_BASE: u16 = 0x0200;
/// The frame pc of a modal trigger's mode choice (CR 603.3c, 700.2a), below
/// [`BASE`] so no target pc moves.
pub(crate) const MODE_PC: u16 = 0x0080;
/// A target code's operand: seat `s` is `s`, slot `i` is `i + 16`.
const SLOT_BASE: u32 = 16;
/// The most words a stack ability's `choices` run holds when the mode word
/// joins its event-group word and a source-LKI snapshot.
const MODE_RUN_MAX: usize = 20;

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
/// candidate for `by` (CR 603.3d); true for a trigger with none. A modal
/// trigger needs some mode whose every target has one (CR 603.3c, 700.2a):
/// with no such mode it is removed rather than put.
pub(super) fn viable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ability: u16,
    by: (u8, u32),
) -> Result<bool, StepError> {
    let Some(t) = trigger_of(cx, ability) else {
        return Ok(true);
    };
    // CR 603.2, 603.3d: "that player controls" reads the event's player, which
    // the stack object holds once put: such a target is judged there, and
    // `stage` removes the ability when it has no legal candidate.
    // CR 603.2, 603.2c, 508.5: the event's object, a total over the event group and the
    // defending player are read the same way.
    if t.effect.targets.iter().any(|s| {
        let f = &s.filter;
        f.reads_event_player()
            || f.reads_group_sum()
            || f.reads_event_object()
            || f.reads_defending()
    }) {
        return Ok(true);
    }
    if t.effect.modes > 0 {
        for m in 0..u32::from(t.effect.modes) {
            if mode_viable(cx, &t.effect, m, u16::MAX, by)? {
                return Ok(true);
            }
        }
        return Ok(false);
    }
    // CR 603.3d: a spec that reads an earlier target is judged over its choices.
    joint::all(cx, (t.effect.targets, t.effect.routine), u16::MAX, by)
}

/// The target indices of mode `m` of `t`'s effect among its one target list
/// (CR 700.2c, `Program::mode_targets`), at most 8.
fn mode_targets<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    t: &Spell<'_>,
    m: u32,
) -> core::ops::Range<usize> {
    let prog = cx.env.derive.prog;
    modes::target_range(prog.mode_targets(t.routine), t.targets.len().min(8), m)
}

/// Whether every target of mode `m` of `t` has a legal candidate for `by`
/// from stack slot `slot` (CR 700.2a: a mode with none is not chosen), and
/// the mode is not one the trigger's source already chose within the
/// trigger's mode memory ("choose one that hasn't been chosen [this turn]",
/// CR 700.2b; [`chosen_modes`]).
pub(crate) fn mode_viable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    t: &Spell<'_>,
    m: u32,
    slot: u16,
    by: (u8, u32),
) -> Result<bool, StepError> {
    if chosen_modes(cx, t, by.1).is_some_and(|(_, bits)| bits >> m & 1 != 0) {
        return Ok(false);
    }
    let rg = mode_targets(cx, t, m);
    let up_to = cx.env.derive.prog.up_to_targets(t.routine);
    for off in 0..t.targets.get(rg.clone()).unwrap_or(&[]).len() {
        let i = rg.start + off;
        if upto::optional(up_to, i) {
            continue;
        }
        if !joint::has_candidate(cx, t.targets, i, (slot, by))? {
            return Ok(false);
        }
    }
    if upto::has_required_distinct_in(up_to, rg.clone()) {
        return joint::distinct_words(cx, t.targets, rg, up_to, 0, slot, by);
    }
    Ok(true)
}

/// The mode memory's link id and the mode bits already chosen for `source`,
/// `None` for a trigger with no memory (`Program::mode_history`). A source
/// that has left holds no new mark, so the modes its waiting triggers chose
/// are read off the stack as well ([`stacked_modes`]).
fn chosen_modes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    t: &Spell<'_>,
    source: u32,
) -> Option<(u16, u16)> {
    let id = crate::marks::modes_link(cx.env.derive.prog.mode_history(t.routine))?;
    let mut bits = crate::marks::link_value(cx.g, source, id);
    let r = cx.g.regions();
    // Engine point (CR 603.10a, 700.2b): wrong, a departed source's waiting
    // triggers forget each other's modes.
    if gx_state::store::resolve(r.slots, ObjRef::from_u32(source)).is_none()
        && !gx_state::mutant::on("departed-source-modes-forgotten")
    {
        bits |= stacked_modes(&r, t.routine, source);
    }
    Some((id, bits))
}

/// The mode bits of the abilities of `source` with routine `routine` on the
/// stack (CR 603.3c, 700.2b). Triggers of an object that has left all wait
/// together, so each is still there while the next one's mode is chosen; they
/// are triggers of the same object, which looks back (603.10a).
fn stacked_modes<B>(r: &gx_state::event::emit::Regions<'_, B>, routine: u16, source: u32) -> u16 {
    zone::segment(r.order, r.zones, r.index, zone::stack(r.n))
        .iter()
        .map(|&x| usize::from(x))
        .filter(|&x| {
            r.slots
                .get(x)
                .is_some_and(|s| s.stack_source == source && s.stack_ability == routine)
        })
        .filter_map(|x| ability_tag_word(r.slots, r.choices, x, MODE_TAG))
        .fold(0, |bits, w| bits | (w & !MODE_TAG) as u16)
}

/// Marks mode `m` chosen on `source` when the trigger remembers its modes
/// (CR 700.2b): one `LinkSet` of the mode bits so far. A source gone from its
/// zone can hold no mark (CR 400.7): the mode word of the stack ability is its
/// record ([`stacked_modes`]).
pub(crate) fn mark_mode<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    t: &Spell<'_>,
    source: u32,
    m: u32,
) -> Result<(), StepError> {
    let Some((id, bits)) = chosen_modes(cx, t, source) else {
        return Ok(());
    };
    if gx_state::store::resolve(cx.g.regions().slots, ObjRef::from_u32(source)).is_none() {
        return Ok(());
    }
    let b = cx.batch()?;
    let value = bits | 1 << m;
    let ev = Event::new(K::LinkSet, b)
        .with_a(source)
        .with_b(u32::from(id) | u32::from(value) << 16);
    cx.emit_with(&ev, &[])?;
    Ok(())
}

/// Whether some mode of `t` has a legal candidate for every target (CR
/// 700.2a).
fn any_mode_viable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    t: &Spell<'_>,
    slot: u16,
    by: (u8, u32),
) -> Result<bool, StepError> {
    for m in 0..u32::from(t.modes) {
        if mode_viable(cx, t, m, slot, by)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The top stack object, its controller (with its source, CR 113.7) and
/// its trigger's targets.
pub(super) fn top<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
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

/// What the stage at a frame pc is to do next.
pub(super) enum Stage {
    /// No choice is left.
    Done,
    /// Seat `.0` makes the choice at the cursor, which has a legal action.
    Ask(u8),
    /// The choice at the cursor lost every action: the ability was removed
    /// from the stack (CR 603.3d, 700.2a), the frame is back at ordering.
    Removed,
    /// The cursor moved to a later target: the stage runs again from the frame,
    /// since a decision is listed at the cursor its frame was read at.
    Moved,
}

/// The stage the frame at `pc` is at. A target at the cursor with no legal
/// candidate (its only candidates left the game with a seat, CR 800.4a)
/// removes the ability from the stack, and with it the run of targets it
/// holds (CR 603.3d, 608.2n); a decision is never posed with no action. The
/// targets of the modes not chosen are skipped (CR 700.2c), so the last one
/// chosen ends the stage and fires ward (702.21a). One candidate test per
/// entry to a stage, never per priority.
pub(super) fn stage<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Stage, StepError> {
    let pc = f.pc;
    if pc == MODE_PC {
        let Some((o, by, t)) = top(cx) else {
            return Ok(Stage::Done);
        };
        if any_mode_viable(cx, &t.effect, o.slot, by)? {
            return Ok(Stage::Ask(by.0));
        }
        return removed(cx, f, o);
    }
    if pc >= DIVIDE_BASE {
        return super::divide::stage(cx, f);
    }
    let Some(i) = pc.checked_sub(BASE) else {
        return Ok(Stage::Done);
    };
    let Some((o, by, t)) = top(cx) else {
        return Ok(Stage::Done);
    };
    let i = usize::from(i);
    // CR 603.3d, 601.2c: a run word's place is skipped and its picks asked past eight.
    let done = |cx: &mut Ctx<'_, '_, J, L, G, C>| finish_targets(cx, f, o, by.0, &t.effect);
    if let Some(s) = super::run::stage(cx, f, (o, by, &t), i, done)? {
        return Ok(s);
    }
    let n = t.effect.targets.len().min(8);
    let rg = {
        let prog = cx.env.derive.prog;
        modes::range_with(cx.g, prog, &t.effect, o, false)
    };
    if i >= n || !rg.has(i) {
        return match rg.next_from(i) {
            Some(k) => {
                cx.set_pc(f.at, BASE + k as u16)?;
                Ok(Stage::Moved)
            }
            None => finish_targets(cx, f, o, by.0, &t.effect),
        };
    }
    let Some(spec) = t.effect.targets.get(i) else {
        return finish_targets(cx, f, o, by.0, &t.effect);
    };
    // CR 603.3d: with no legal choice for one of its targets the ability is removed before the first
    // is asked for. [`viable`] judges every other trigger, but only the object on the stack keeps
    // the defending player (CR 508.5).
    if i == 0
        && t.effect.modes == 0
        && t.effect.targets.iter().any(|s| s.filter.reads_defending())
        && !joint::all(cx, (t.effect.targets, t.effect.routine), o.slot, by)?
    {
        return removed(cx, f, o);
    }
    let mask = upto::mask_of(cx, o.slot);
    // CR 603.3d, 601.2c: a word whose number is read from the game ends at it.
    if let Some(end) = super::count::past(cx, (o, by), &t, (mask, i, n))? {
        cx.set_pc(f.at, BASE + end as u16)?;
        return Ok(Stage::Moved);
    }
    let has = if upto::optional(mask, i) {
        // CR 601.2c, 603.3d: an "up to" target with no candidate is not asked
        // (its only answer would be `DONE`): it and the rest of its word stay
        // unchosen, and the stage goes on at the target after the word.
        if skip_empty(cx, f, (o.slot, by), &t, (mask, i, n))? {
            return Ok(Stage::Moved);
        }
        true
    } else if upto::continues(mask, i)
        || super::super::cast::candidates::total::has_cap(cx, o.slot, i)
    {
        let mut found = false;
        listed(
            cx,
            (t.effect.targets, i),
            (o.slot, t.effect.modes == 0),
            by,
            |_| {
                found = true;
                false
            },
        )?;
        found
    } else {
        first_candidate(cx, spec, o.slot, by)?.is_some()
    };
    if has {
        return Ok(Stage::Ask(by.0));
    }
    removed(cx, f, o)
}

/// Fires becomes-target triggers after the trigger's targets are chosen (CR
/// 601.2c, 603.3d), then moves to the share stage when the trigger divides an
/// amount among its chosen targets (CR 601.2d), else ends the stage.
fn finish_targets<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    seat: u8,
    effect: &Spell<'_>,
) -> Result<Stage, StepError> {
    crate::trigger::becomes_target::targeted(cx, o, seat)?;
    if effect.divide > 0
        && let Some(first) = super::divide::next(cx, o, effect, 0)
    {
        cx.set_pc(f.at, DIVIDE_BASE + first as u16)?;
        return Ok(Stage::Moved);
    }
    Ok(Stage::Done)
}

/// Moves the cursor past the word of "up to" target `i`, left unchosen, when
/// `i` has no candidate (CR 601.2c); whether it did.
fn skip_empty<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (slot, by): (u16, (u8, u32)),
    t: &Trigger<'_>,
    (mask, i, n): (u16, usize, usize),
) -> Result<bool, StepError> {
    if upto::empty_asked() {
        return Ok(false);
    }
    let mut found = false;
    listed(
        cx,
        (t.effect.targets, i),
        (slot, t.effect.modes == 0),
        by,
        |_| {
            found = true;
            false
        },
    )?;
    if !found {
        cx.set_pc(f.at, BASE + upto::word_end(mask, i, n) as u16)?;
    }
    Ok(!found)
}

/// Removes the triggered ability whose mode, target or share the frame `f` asks for
/// (CR 603.3c, 603.3d); false (no change) when `f` orders triggers.
#[cold]
pub(in crate::control) fn take_off<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<bool, StepError> {
    if f.pc < MODE_PC {
        return Ok(false);
    }
    let Some((o, _, _)) = top(cx) else {
        return Ok(false);
    };
    removed(cx, f, o).map(|_| true)
}

/// Pops the ability `o` off the stack and puts the frame back at ordering, the
/// pop and the pc reset all or nothing (D4), as `put`'s rows are.
/// A stall between them under an open mark
/// would leave this stage reading the ability below. Rare path, so the
/// savepoint is taken always.
fn removed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> Result<Stage, StepError> {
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

/// The decision's list: the modes that have a legal candidate for every
/// target of them at the mode stage (CR 603.3c, 700.2a), every legal
/// candidate for the target at the frame's cursor at a target stage. A
/// view-pool capacity stall is returned, so `step` and `apply` count it (D5).
pub(super) fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if f.pc == MODE_PC {
        let Some((o, by, t)) = top(cx) else {
            return Ok(());
        };
        for m in 0..u32::from(t.effect.modes) {
            if (mode_viable(cx, &t.effect, m, o.slot, by)?
                || gx_state::mutant::on("trigger-mode-listed-without-target"))
                && !sink.push(code(class::CHOOSE, m))
            {
                return Ok(());
            }
        }
        return Ok(());
    }
    if f.pc >= DIVIDE_BASE {
        return super::divide::enumerate(cx, f, sink);
    }
    let Some(i) = f.pc.checked_sub(BASE) else {
        return Ok(());
    };
    let Some((o, by, t)) = top(cx) else {
        return Ok(());
    };
    if let Some(r) = super::run::enumerate(cx, (o, by, &t), usize::from(i), sink) {
        return r;
    }
    let ts = (t.effect.targets, usize::from(i));
    if !upto::offer_done(cx, o.slot, usize::from(i), sink)? {
        return Ok(());
    }
    listed(cx, ts, (o.slot, t.effect.modes == 0), by, |c| {
        sink.push(code(class::CHOOSE, c));
        true
    })
}

/// Answers the mode decision or a target decision (CR 603.3c, 700.2a). The
/// mode's `CHOOSE` code is written to the stack ability's `choices` run as a
/// [`MODE_TAG`] word, and the stage moves to that mode's first target (700.2c),
/// or past the target stage when the mode has none. A target is checked
/// against the stack object's colours and types (CR 702.16b, 702.11d,
/// following LKI when the source has left), written to the stack object by
/// `StackWord`, and the cursor moves on (CR 603.3d, 601.2c).
pub(super) fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    if f.pc == MODE_PC {
        let (o, by, t) = top(cx).ok_or(StepError::OutOfRange)?;
        let m = arg_of(action);
        if class_of(action) != class::CHOOSE
            || m >= u32::from(t.effect.modes)
            || !mode_viable(cx, &t.effect, m, o.slot, by)?
        {
            return Err(StepError::OutOfRange);
        }
        mark_mode(cx, &t.effect, by.1, m)?;
        write_mode(cx, o, MODE_TAG | 1u32 << m)?;
        // CR 700.17: the controller faces a dilemma.
        crate::trigger::dilemma::record(cx, by.0)?;
        let first = {
            let prog = cx.env.derive.prog;
            modes::range_with(cx.g, prog, &t.effect, o, false).next_from(0)
        };
        return cx.set_pc(f.at, first.map_or(0, |k| BASE + k as u16));
    }
    if f.pc >= DIVIDE_BASE {
        return super::divide::resume(cx, f, action);
    }
    let i = f.pc.checked_sub(BASE).ok_or(StepError::OutOfRange)?;
    let (o, by, t) = top(cx).ok_or(StepError::OutOfRange)?;
    if let Some(r) = super::run::resume(cx, f, (o, by, &t), action) {
        return r;
    }
    let spec = *t
        .effect
        .targets
        .get(usize::from(i))
        .ok_or(StepError::OutOfRange)?;
    let n = super::run::whole(cx, (o, by, &t), t.effect.targets.len().min(8) as u8)?;
    // CR 601.2c: `DONE` leaves this "up to" target and the rest of its word
    // unchosen.
    let mask = upto::mask_of(cx, o.slot);
    if action == upto::DONE
        && upto::optional(mask, usize::from(i))
        && super::super::cast::candidates::total::allows_done(cx, o.slot, usize::from(i))?
    {
        let end = upto::word_end(mask, usize::from(i), usize::from(n));
        return cx.set_pc(f.at, BASE + end as u16);
    }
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
    // (follows the ability's source live or via LKI).
    let colours = target::stack_colours(cx, o.to_u32())?;
    if v == o.to_u32()
        || !target::legal_from(cx, &spec, v, by, colours, o.to_u32())?
        || upto::repeats(cx, o, v, usize::from(i))
        || !super::super::cast::candidates::total::within_cap(
            cx,
            o,
            t.effect.routine,
            Some((usize::from(i), v)),
        )?
    {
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

/// Writes the tagged mode word `word` into stack ability `o`'s `choices` run,
/// appended after what the run already holds — its event-group word and a
/// source-LKI snapshot when either is there — so neither is clobbered
/// (D-ARCH1). A run that already exists is released and rewritten at its new
/// length: `StackWord` rewrites only a run of the count it is given.
pub(crate) fn write_mode<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    word: u32,
) -> Result<(), StepError> {
    let mut buf = [0u32; MODE_RUN_MAX];
    let (have, n) = {
        let r = cx.g.regions();
        let at = r.slots.get(usize::from(o.slot)).map_or(0, |s| s.choice_at);
        let lone = gx_state::event::emit::lone_group_word(at);
        match stack_word::run(at) {
            // The word of a lone event object goes in the run with the mode's (#6576).
            None if let Some(word) = lone => {
                *buf.first_mut().ok_or(StepError::OutOfRange)? = word;
                (true, 1)
            }
            None => (stack_word::lone_of(at).is_some(), 0),
            Some((first, count)) if count < MODE_RUN_MAX => {
                let words = r
                    .choices
                    .get(first..first + count)
                    .ok_or(StepError::OutOfRange)?;
                buf.get_mut(..count)
                    .ok_or(StepError::OutOfRange)?
                    .copy_from_slice(words);
                (true, count)
            }
            Some(_) => return Err(StepError::OutOfRange),
        }
    };
    if let Some(dst) = buf.get_mut(n) {
        *dst = word;
    }
    let words = buf.get(..n + 1).ok_or(StepError::OutOfRange)?;
    let m = guard::<J, L, G>(cx.g, cx.log).map_err(super::super::stall)?;
    if let Err(e) = mode_words(cx, o, words, have) {
        undo_guard::<J, L, G>(cx.g, cx.d, cx.log, m)?;
        return Err(e);
    }
    commit_guard::<J, L, G>(cx.g, cx.log, m).map_err(|e| StepError::from(EmitError::Mark(e)))
}

/// [`write_mode`]'s rows: release `o`'s run when it had one, then write `words`
/// as the run's whole content.
fn mode_words<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    words: &[u32],
    release: bool,
) -> Result<(), StepError> {
    let b = cx.batch()?;
    if release {
        let rel = stack_word::c(stack_word::CHOICES, 0, 1) | stack_word::RELEASE;
        let ev = Event::new(K::StackWord, b).with_a(o.to_u32()).with_c(rel);
        cx.emit_with(&ev, &[])?;
    }
    for (i, &w) in words.iter().enumerate() {
        let c = stack_word::c(stack_word::CHOICES, i as u8, words.len() as u8);
        let ev = Event::new(K::StackWord, b)
            .with_a(o.to_u32())
            .with_b(w)
            .with_c(c);
        cx.emit_with(&ev, &[])?;
    }
    Ok(())
}
