//! `gx-core::control::trigger::modes`: the mode stage of a triggered ability,
//! as it is put on the stack (CR 603.3c, 700.2, 700.2a, 700.2b, 700.2d).
//!
//! The controller names one mode at a time, as a spell's mode stage does
//! (`cast::modes::several`): every mode not yet chosen whose targets can be
//! chosen, and `DONE` once `Program::mode_pick`'s `min` are. The bits chosen so
//! far are the ability's [`MODE_TAG`] word, written after each answer, so the
//! frame holds nothing beside its pc. The stage ends at `max` modes, at `DONE`,
//! or when no other mode can be chosen; a "choose one" trigger ends at its first
//! answer. A trigger that chooses no mode ("up to one"), or that cannot choose as
//! many as it must, is removed from the stack.
//!
//! Cost: one `Program::mode_pick` per stage entry of a modal trigger; any other
//! trigger never comes here.
//!
//! Design: [08-triggers.md](../../../../../docs/hld/08-triggers.md).

use gx_prog::spell::{ModePick, Spell};
use gx_state::event::emit::MODE_TAG;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::cast::candidates::upto::DONE;
use super::super::cast::{mode_of, modes};
use super::targets::{self, BASE, Stage, mode_viable};
use super::{Ctx, FrameRef, GameStore, StepError};
use crate::legal::{Sink, arg_of, class, class_of, code};

/// The pick of trigger `t` for `by`, its controller and source (CR 700.2, 700.2d).
fn pick_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    t: &Spell<'_>,
    by: (u8, u32),
) -> Result<ModePick, StepError> {
    // Engine point (CR 603.3c, 700.2d): wrong, a trigger always chooses one mode.
    if gx_state::mutant::on("trigger-chooses-one-mode") {
        return Ok(ModePick::ONE);
    }
    modes::several::pick_now(cx, t.routine, by)
}

/// Whether as many modes of `t` as it must choose, one at least, have a legal
/// candidate for each of their targets (CR 603.3c, 700.2a), for `by` from stack
/// slot `slot`.
pub(super) fn enough<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    t: &Spell<'_>,
    slot: u16,
    by: (u8, u32),
) -> Result<bool, StepError> {
    let mut need = pick_of(cx, t, by)?.min.max(1);
    for m in 0..u32::from(t.modes) {
        if mode_viable(cx, t, m, slot, by)? {
            need -= 1;
            if need == 0 {
                return Ok(true);
            }
        }
    }
    Ok(false)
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
    Ok(!again && mode_viable(cx, t, m, slot, by)?)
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
        return match enough(cx, &t.effect, o.slot, by)? {
            true => Ok(Stage::Ask(by.0)),
            false => targets::removed(cx, f, o),
        };
    }
    for m in 0..u32::from(t.effect.modes) {
        if offered(cx, &t.effect, (word, m), o.slot, by)? {
            return Ok(Stage::Ask(by.0));
        }
    }
    // Its only answer would be `DONE`; too few modes, when a seat has left since (CR 800.4a).
    if word.count_ones() < u32::from(pick_of(cx, &t.effect, by)?.min) {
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
    if word.count_ones() >= u32::from(pick_of(cx, &t.effect, by)?.min) {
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
    let pick = pick_of(cx, &t.effect, by)?;
    if action == DONE && word.count_ones() >= u32::from(pick.min) {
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
    targets::mark_mode(cx, &t.effect, by.1, m)?;
    let word = word | 1 << m;
    targets::write_mode(cx, o, MODE_TAG | word)?;
    if word.count_ones() < u32::from(pick.max) {
        return Ok(());
    }
    end(cx, f, (o, by.0, &t.effect))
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
