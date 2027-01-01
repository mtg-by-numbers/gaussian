//! `gx-core::control::activate::divide`: the shares of a divided activated
//! ability (CR 602.2b, 601.2d).
//!
//! After its targets, an ability whose `divide` is set announces how its amount
//! is divided: one `Choose` decision of the activator per chosen target, at
//! least 1 each, the last taking what is left (the bounds are a spell's,
//! [`share_bounds`]). Each share is written to the stack object's `choices` run
//! as a spell's is (over a run word, one for each pick: `cast::divide`), and resolution reads it back (`TARGET_SHARE`, CR 608.2b).
//!
//! Cost: an ability whose `divide` is 0 pays one compare after its targets.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::spell::Ability;
use gx_state::event::{Event, EventKind as K, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::cast::{announce, divide, share_of};
use super::{CURSOR, SEAT, stage, targets};
use crate::control::{Ask, Ctx, DecisionKind, Flow, FrameRef, GameStore, StepError};
use crate::legal::{Sink, arg_of, class, class_of, code};

/// The next chosen target at or after the frame's cursor that takes a share
/// (CR 601.2d): an "up to" target left unchosen takes none.
fn next<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    from: usize,
) -> Option<usize> {
    let o = targets::stack_obj(cx, f);
    let prog = cx.env.derive.prog;
    divide::next(cx.g, (prog, false), &ab.effect, o, from)
}

/// The stage after the targets (CR 602.2b): the first share when the ability
/// divides and has a chosen target, else the cost total.
pub(super) fn after_targets<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
) -> Result<(), StepError> {
    if ab.effect.divide > 0
        && let Some(first) = next(cx, f, ab, 0)
    {
        cx.set(f.at as usize + CURSOR, 1, first as u64)?;
        return cx.set_pc(f.at, stage::DIVIDE);
    }
    chosen(cx, f)
}

/// The targets and their shares are chosen (CR 602.2b, 601.2c): what they are now targets of is heard,
/// before a cost can take one of them, or what hears it, away. Then the cost total.
fn chosen<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    let (o, seat) = (targets::stack_obj(cx, f), cx.read(f.at as usize + SEAT, 1));
    crate::trigger::becomes_target::chosen(cx, o, seat as u8)?;
    cx.set_pc(f.at, stage::TOTAL)
}

/// The share stage (CR 601.2d, 602.2b): a decision of the activator while a
/// chosen target has none yet (the cursor moves to it), else the cost total.
pub(super) fn step<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    ab: &Ability<'_>,
) -> Result<Flow, StepError> {
    let i = cx.read(f.at as usize + CURSOR, 1) as usize;
    let Some(n) = next(cx, f, ab, i) else {
        return chosen(cx, f).map(|()| Flow::Continue);
    };
    if n != i {
        cx.set(f.at as usize + CURSOR, 1, n as u64)?;
    }
    Ok(Flow::Decide(Ask {
        seat,
        answerer: seat,
        kind: DecisionKind::Choose,
    }))
}

/// The bounds of the share at the cursor (CR 601.2d).
fn bounds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
) -> Result<(usize, u16, u16), StepError> {
    let at = f.at as usize;
    let i = cx.read(at + CURSOR, 1) as usize;
    let o = targets::stack_obj(cx, f);
    let seat = cx.read(at + SEAT, 1) as u8;
    let total = divide::total(cx, (&ab.effect, true), (o, seat), Some(at))?;
    let prog = cx.env.derive.prog;
    let (lo, hi) = announce::share_bounds(cx.g, prog, o, &ab.effect, (i, total));
    // Wrong engine (point `activate-share-may-be-zero`): a share of 0 is offered.
    let lo = if gx_state::mutant::on("activate-share-may-be-zero") {
        0
    } else {
        lo
    };
    Ok((i, lo, hi))
}

/// The share decision's list: every amount from the least to the most.
pub(super) fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    kind: DecisionKind,
    ab: &Ability<'_>,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if kind != DecisionKind::Choose {
        return Ok(());
    }
    let (_, lo, hi) = bounds(cx, f, ab)?;
    let (lo, hi) = (u32::from(lo), u32::from(hi));
    for v in lo..=hi.min(lo + crate::legal::LIST as u32) {
        if !sink.push(code(class::CHOOSE, v)) {
            break;
        }
    }
    Ok(())
}

/// Answers a share decision (CR 601.2d): written to the stack object, two to a
/// word, and the cursor moves to the next chosen target.
pub(super) fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    action: u32,
) -> Result<(), StepError> {
    if class_of(action) != class::CHOOSE {
        return Err(StepError::OutOfRange);
    }
    let (i, lo, hi) = bounds(cx, f, ab)?;
    let v = arg_of(action);
    if v < u32::from(lo) || v > u32::from(hi) {
        return Err(StepError::OutOfRange);
    }
    let o = targets::stack_obj(cx, f);
    let prog = cx.env.derive.prog;
    let end = divide::end(cx.g, prog, &ab.effect, o);
    // Wrong engine (point `activate-share-dropped`): the share is never written.
    if gx_state::mutant::on("activate-share-dropped") {
        let n = next(cx, f, ab, i + 1).unwrap_or(end);
        return cx.set(f.at as usize + CURSOR, 1, n as u64);
    }
    // Two shares a word: keep the other half (target i ^ 1).
    let (w, high) = stack_word::share_at(i);
    let other = u32::from(share_of(cx.g, o, i ^ 1));
    let word = if high {
        other | v << 16
    } else {
        v | other << 16
    };
    let words = divide::words(cx.g, prog, &ab.effect, o);
    let b = cx.batch()?;
    let ev = Event::new(K::StackWord, b)
        .with_a(o.to_u32())
        .with_b(word)
        .with_c(stack_word::c(stack_word::CHOICES, w as u8, words));
    cx.emit_with(&ev, &[])?;
    let next = next(cx, f, ab, i + 1).unwrap_or(end);
    cx.set(f.at as usize + CURSOR, 1, next as u64)
}
