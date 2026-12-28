//! `gx-core::control::trigger::divide`: the shares of a divided triggered
//! ability (CR 603.3d, 601.2d).
//!
//! After its targets, a triggered ability whose `divide` is set announces how
//! its amount is divided: one `Choose` decision of its controller per chosen
//! target, at least 1 each, the last taking what is left (`announce::share_bounds`).
//! `TriggerOrder`'s pc holds `DIVIDE_BASE` plus the target index, keeping the
//! frame its header (04). A trigger whose word is a run word divides over its picks, and the
//! amount may be the number that bounds the word (`cast::divide`). Shares go into the stack object's `choices` run, read
//! back by `TARGET_SHARE` (CR 608.2b). Cost: one compare when `divide` is 0.
//!
//! Design: [08-triggers.md](../../../../../docs/hld/08-triggers.md).

use gx_prog::spell::Spell;
use gx_state::event::{Event, EventKind as K, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::cast::{announce, divide, share_of};
use super::targets::{self, DIVIDE_BASE, Stage};
use super::{Ctx, FrameRef, GameStore, StepError};
use crate::legal::{Sink, arg_of, class, class_of, code};

/// The next chosen target at or after `from` taking a share (CR 601.2d).
pub(super) fn next<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    effect: &Spell<'_>,
    from: usize,
) -> Option<usize> {
    let prog = cx.env.derive.prog;
    divide::next(cx.g, (prog, false), effect, o, from)
}

/// The share stage (CR 603.3d, 601.2d): asks the controller while a chosen
/// target has no share yet, else done.
pub(super) fn stage<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Stage, StepError> {
    let Some(i) = f.pc.checked_sub(DIVIDE_BASE).map(usize::from) else {
        return Ok(Stage::Done);
    };
    let Some((o, by, t)) = targets::top(cx) else {
        return Ok(Stage::Done);
    };
    let Some(n) = next(cx, o, &t.effect, i) else {
        return Ok(Stage::Done);
    };
    if n != i {
        cx.set_pc(f.at, DIVIDE_BASE + n as u16)?;
        return Ok(Stage::Moved);
    }
    Ok(Stage::Ask(by.0))
}

/// The bounds of the share at the frame's pc (CR 601.2d).
fn bounds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(ObjRef, usize, u16, u16), StepError> {
    let i =
        f.pc.checked_sub(DIVIDE_BASE)
            .map(usize::from)
            .ok_or(StepError::OutOfRange)?;
    let (o, by, t) = targets::top(cx).ok_or(StepError::OutOfRange)?;
    let total = divide::total(cx, (&t.effect, true), (o, by.0), None)?;
    let prog = cx.env.derive.prog;
    let (lo, hi) = announce::share_bounds(cx.g, prog, o, &t.effect, (i, total));
    // Wrong engine (`trigger-share-may-be-zero`): a share of 0 is offered.
    let lo = if gx_state::mutant::on("trigger-share-may-be-zero") {
        0
    } else {
        lo
    };
    Ok((o, i, lo, hi))
}

/// The share decision's list: every amount from `lo` to `hi`.
pub(super) fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let (_, _, lo, hi) = bounds(cx, f)?;
    let (lo, hi) = (u32::from(lo), u32::from(hi));
    for v in lo..=hi.min(lo + crate::legal::LIST as u32) {
        if !sink.push(code(class::CHOOSE, v)) {
            break;
        }
    }
    Ok(())
}

/// Answers a share decision (CR 603.3d, 601.2d): written two to a word.
pub(super) fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    if class_of(action) != class::CHOOSE {
        return Err(StepError::OutOfRange);
    }
    let (o, i, lo, hi) = bounds(cx, f)?;
    let v = arg_of(action);
    if v < u32::from(lo) || v > u32::from(hi) {
        return Err(StepError::OutOfRange);
    }
    let (_, _, t) = targets::top(cx).ok_or(StepError::OutOfRange)?;
    let prog = cx.env.derive.prog;
    let end = divide::end(cx.g, prog, &t.effect, o);
    let words = divide::words(cx.g, prog, &t.effect, o);
    // Wrong engine (`trigger-share-dropped`): the share is never written.
    if !gx_state::mutant::on("trigger-share-dropped") {
        let (w, high) = stack_word::share_at(i);
        let other = u32::from(share_of(cx.g, o, i ^ 1));
        let word = if high {
            other | v << 16
        } else {
            v | other << 16
        };
        let b = cx.batch()?;
        let ev = Event::new(K::StackWord, b)
            .with_a(o.to_u32())
            .with_b(word)
            .with_c(stack_word::c(stack_word::CHOICES, w as u8, words));
        cx.emit_with(&ev, &[])?;
    }
    let n = next(cx, o, &t.effect, i + 1).unwrap_or(end);
    cx.set_pc(f.at, DIVIDE_BASE + n as u16)
}
