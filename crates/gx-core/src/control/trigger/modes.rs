//! `gx-core::control::trigger::modes`: the mode stage of a triggered ability,
//! as it is put on the stack (CR 603.3c, 700.2, 700.2a, 700.2b, 700.2d).
//!
//! The controller names one mode at a time, as a spell's mode stage does
//! (`cast::modes::several`): every mode not yet chosen whose targets can be
//! chosen, and `DONE` once `Program::mode_pick`'s `min` are. The bits chosen so
//! far are the ability's [`MODE_TAG`] word, written after each answer, so the
//! frame holds nothing beside its pc. The stage ends at `max` modes, at `DONE`,
//! or when no other mode can be chosen; a "choose one" trigger ends at its first
//! answer. A mode chosen at random is drawn among the same modes and asks nobody ([`draw`]); modes
//! that "must target a different player" each need a player of their own ([`apart`]); modes that
//! "you may choose" are all chosen or none ([`may_end`]). A trigger that chooses no mode ("up to one"), or that cannot choose as
//! many as it must, is removed from the stack.
//!
//! Cost: one `Program::mode_pick` per stage entry of a modal trigger; any other
//! trigger never comes here.
//!
//! Design: [08-triggers.md](../../../../../docs/hld/08-triggers.md).

use gx_prog::spell::{CountRead, ModePick, PickBy, Spell};
use gx_state::event::emit::MODE_TAG;
use gx_state::event::{EmitError, Event, Purpose, commit_guard, guard, undo_guard};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::activate::costs::random;
use super::super::cast::candidates::feasible::joint;
use super::super::cast::candidates::upto::{self, DONE};
use super::super::cast::{mode_of, modes};
use super::targets::{self, BASE, Stage, mode_viable};
use super::{Ctx, FrameRef, GameStore, StepError};
use crate::legal::{Sink, arg_of, class, class_of, code};

/// The ability of a trigger that is not on the stack yet: its X is read once it is.
pub(super) const UNSTACKED: ObjRef = ObjRef {
    slot: u16::MAX,
    incarnation: 0,
};

/// The pick of trigger `t`, `o` on the stack, for `by`, its controller and source (CR 700.2,
/// 700.2d). "Choose up to X" (`CountRead::MODES`) reads X here: at most that many modes.
fn pick_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    t: &Spell<'_>,
    (o, by): (ObjRef, (u8, u32)),
) -> Result<ModePick, StepError> {
    // Engine point (CR 603.3c, 700.2d): wrong, a trigger always chooses one mode.
    if gx_state::mutant::on("trigger-chooses-one-mode") {
        return Ok(ModePick::ONE);
    }
    let mut pick = modes::several::pick_now(cx, t.routine, by)?;
    if pick.max > 1
        && o.slot != UNSTACKED.slot
        && let Some(read) = cx.env.derive.prog.trigger_count(t.routine)
        && read.start == CountRead::MODES
    {
        // Engine point (CR 700.2, wrong): any number of modes, whatever X is.
        let any = gx_state::mutant::on("modes-up-to-x-unbounded");
        let x = super::count::read_count(cx, (o, by.0), (true, t), read)?;
        pick.max = if any {
            pick.max
        } else {
            x.min(usize::from(pick.max)) as u8
        };
    }
    Ok(pick)
}

/// Whether as many modes of `t` as it must choose, one at least, have a legal
/// candidate for each of their targets (CR 603.3c, 700.2a), for `by` and the ability `o`.
pub(super) fn enough<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    t: &Spell<'_>,
    o: ObjRef,
    by: (u8, u32),
) -> Result<bool, StepError> {
    let (slot, pick) = (o.slot, pick_of(cx, t, (o, by))?);
    // CR 603.3c: "up to" none chooses no mode.
    if pick.max == 0 {
        return Ok(false);
    }
    let mut need = pick.min.max(1);
    let mut word = 0;
    for m in 0..u32::from(t.modes) {
        if mode_viable(cx, t, m, slot, by)? {
            word |= 1 << m;
            need -= 1;
            if need == 0 {
                return apart(cx, t, word, slot, by);
            }
        }
    }
    Ok(false)
}

/// Whether the modes `word` can all have their targets when each must target a different
/// player (CR 601.2c, 700.2c): the targets of all modes are then the places of one word, and
/// each of these modes needs a player of its own. True for a trigger without that rule, whose
/// words end with their mode.
fn apart<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    t: &Spell<'_>,
    word: u32,
    slot: u16,
    by: (u8, u32),
) -> Result<bool, StepError> {
    let up_to = cx.env.derive.prog.up_to_targets(t.routine);
    if word.count_ones() < 2 || !upto::has_required_distinct(up_to) {
        return Ok(true);
    }
    let n = t.targets.len().min(8);
    let offsets = cx.env.derive.prog.mode_targets(t.routine);
    let chosen = (0..u32::from(t.modes))
        .filter(|m| word & 1 << m != 0)
        .flat_map(|m| modes::target_range(offsets, n, m))
        .fold(0u8, |mask, i| mask | 1 << i);
    joint::distinct_words(cx, t.targets, 0..n, up_to, !chosen, slot, by)
}

/// Whether the mode stage may end with the modes `word`: `min` of them, or none when the
/// controller may decline ("you may choose two", CR 700.2b).
fn may_end(pick: ModePick, word: u32) -> bool {
    word.count_ones() >= u32::from(pick.min) || word == 0 && pick.by == PickBy::MayDecline
}

/// Chooses the mode of a "choose one at random" trigger (CR 700.2b, 603.3c): each mode that can
/// be chosen is as likely, a `Chance` row of `Purpose::Pick` naming one, and a single one is no
/// draw. The players see it as the ability is put on the stack. The draw and what it chose are
/// all or nothing (D4): the stage run again after a stall draws anew.
#[cold]
fn draw<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    at: (ObjRef, (u8, u32), &Spell<'_>),
) -> Result<Stage, StepError> {
    let m = guard::<J, L, G>(cx.g, cx.log).map_err(super::super::stall)?;
    if let Err(e) = drawn(cx, f, at) {
        undo_guard::<J, L, G>(cx.g, cx.d, cx.log, m)?;
        return Err(e);
    }
    commit_guard::<J, L, G>(cx.g, cx.log, m).map_err(|e| StepError::from(EmitError::Mark(e)))?;
    Ok(Stage::Moved)
}

/// [`draw`]'s rows.
fn drawn<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, by, t): (ObjRef, (u8, u32), &Spell<'_>),
) -> Result<(), StepError> {
    let mut can = 0u32;
    for m in 0..u32::from(t.modes) {
        can |= u32::from(offered(cx, t, (0, m), o.slot, by)?) << m;
    }
    let n = can.count_ones();
    let mut x = 0;
    if n > 1 {
        x = random::pick(cx, n)?;
        let b = cx.batch()?;
        let row = Event::chance(b, Purpose::Pick, n, x, C::FLAG).with_seat(by.0);
        cx.emit_with(&row, &[])?;
    }
    // Engine point (CR 700.2b): wrong, the first mode is taken, whatever was drawn.
    if gx_state::mutant::on("random-mode-takes-first") {
        x = 0;
    }
    let m = (0..u32::from(t.modes))
        .filter(|m| can & 1 << m != 0)
        .nth(x as usize)
        .ok_or(StepError::OutOfRange)?;
    choose(cx, f, (o, by, t), (0, m), 1)
}

/// Whether mode `m` can be added to the modes `word` (CR 700.2a, 700.2d: each once).
fn offered<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    t: &Spell<'_>,
    (word, m): (u32, u32),
    slot: u16,
    by: (u8, u32),
) -> Result<bool, StepError> {
    // Engine point (CR 700.2d): wrong, a mode is offered again.
    let again = word & 1 << m != 0 && !gx_state::mutant::on("trigger-mode-offered-again");
    Ok(!again && mode_viable(cx, t, m, slot, by)? && apart(cx, t, word | 1 << m, slot, by)?)
}

/// What the mode stage is to do next (module doc).
pub(super) fn stage<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Stage, StepError> {
    let Some((o, by, t)) = targets::top(cx) else {
        return Ok(Stage::Done);
    };
    let word = mode_of(cx.g, o);
    if word == 0 {
        if !enough(cx, &t.effect, o, by)? {
            return targets::removed(cx, f, o);
        }
        return match pick_of(cx, &t.effect, (o, by))?.by {
            PickBy::Random => draw(cx, f, (o, by, &t.effect)),
            PickBy::Choice | PickBy::MayDecline => Ok(Stage::Ask(by.0)),
        };
    }
    for m in 0..u32::from(t.effect.modes) {
        if offered(cx, &t.effect, (word, m), o.slot, by)? {
            return Ok(Stage::Ask(by.0));
        }
    }
    // Its only answer would be `DONE`; too few modes, when a seat has left since (CR 800.4a).
    if word.count_ones() < u32::from(pick_of(cx, &t.effect, (o, by))?.min) {
        return targets::removed(cx, f, o);
    }
    end(cx, f, (o, by.0, &t.effect))?;
    Ok(Stage::Moved)
}

/// Lists the modes that can be chosen, then `DONE` once enough are (CR 603.3c, 700.2a).
pub(super) fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let Some((o, by, t)) = targets::top(cx) else {
        return Ok(());
    };
    let word = mode_of(cx.g, o);
    for m in 0..u32::from(t.effect.modes) {
        if (offered(cx, &t.effect, (word, m), o.slot, by)?
            || gx_state::mutant::on("trigger-mode-listed-without-target"))
            && !sink.push(code(class::CHOOSE, m))
        {
            return Ok(());
        }
    }
    if may_end(pick_of(cx, &t.effect, (o, by))?, word) {
        sink.push(DONE);
    }
    Ok(())
}

/// Answers the mode stage: a mode joins the ability's mode word, `DONE` ends the
/// stage, and with no mode chosen the ability leaves the stack (CR 603.3c).
pub(super) fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    let (o, by, t) = targets::top(cx).ok_or(StepError::OutOfRange)?;
    let word = mode_of(cx.g, o);
    let pick = pick_of(cx, &t.effect, (o, by))?;
    if action == DONE && may_end(pick, word) {
        if word == 0 {
            return targets::removed(cx, f, o).map(|_| ());
        }
        return end(cx, f, (o, by.0, &t.effect));
    }
    let m = arg_of(action);
    if class_of(action) != class::CHOOSE
        || m >= u32::from(t.effect.modes)
        || !offered(cx, &t.effect, (word, m), o.slot, by)?
    {
        return Err(StepError::OutOfRange);
    }
    choose(cx, f, (o, by, &t.effect), (word, m), pick.max)
}

/// Mode `m` joins the modes `word` of the ability `o`; at `max` modes the stage ends.
fn choose<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, by, t): (ObjRef, (u8, u32), &Spell<'_>),
    (word, m): (u32, u32),
    max: u8,
) -> Result<(), StepError> {
    targets::mark_mode(cx, t, by.1, m)?;
    let word = word | 1 << m;
    targets::write_mode(cx, o, MODE_TAG | word)?;
    if word.count_ones() < u32::from(max) {
        return Ok(());
    }
    end(cx, f, (o, by.0, t))
}

/// The modes are chosen: the first target of any of them is next, or none is (CR 700.2c).
fn end<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, seat, effect): (ObjRef, u8, &Spell<'_>),
) -> Result<(), StepError> {
    // CR 700.17: the controller faces a dilemma.
    crate::trigger::dilemma::record(cx, seat)?;
    let first = {
        let prog = cx.env.derive.prog;
        modes::range_with(cx.g, prog, effect, o, false).next_from(0)
    };
    cx.set_pc(f.at, first.map_or(0, |k| BASE + k as u16))
}
