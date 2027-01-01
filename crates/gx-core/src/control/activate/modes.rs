//! `gx-core::control::activate::modes`: the mode of a modal activated
//! ability, chosen as it is activated (CR 602.2b, 601.2b, 700.2a to 700.2c).
//!
//! The mode stage runs after the ability is on the stack and before its
//! costs are announced and its targets chosen. It lists the modes that have
//! a legal candidate for every target of theirs, writes the pick to the
//! stack object the way a triggered ability's is written, and sets the
//! target cursor on the first target of that mode; the target stage then
//! walks the chosen mode's targets alone ([`next`]).
//!
//! Cost: an ability with no modes never enters this module.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md) "Modes and their targets".

use gx_prog::spell::Ability;
use gx_state::event::emit::MODE_TAG;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::cast::modes;
use super::super::trigger::targets::{mark_mode, mode_viable, write_mode};
use super::{CURSOR, OBJ, SEAT, flex, stage, targets, xcost};
use crate::control::{Ctx, FrameRef, GameStore, StepError};
use crate::legal::{Sink, arg_of, class, class_of, code};

/// Whether some mode of `ab` has a legal candidate for every target of it
/// (CR 700.2a), judged before the ability is on the stack.
pub(super) fn any_viable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    by: (u8, u32),
    ab: &Ability<'_>,
) -> bool {
    (0..u32::from(ab.effect.modes))
        .any(|m| matches!(mode_viable(cx, &ab.effect, m, u16::MAX, by), Ok(true)))
}

/// The stage an ability's frame starts at after it is put (CR 601.2b, 602.2b):
/// the mode first, then the announcement, then the targets.
pub(super) fn first_stage(ab: &Ability<'_>) -> u16 {
    if ab.effect.modes > 0 && !gx_state::mutant::on("activate-skips-mode-stage") {
        stage::MODE
    } else if flex::any(ab) || xcost::announces(ab) {
        stage::ANNOUNCE
    } else {
        stage::TARGETS
    }
}

/// The frame's seat and source.
fn by<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> (u8, u32) {
    let at = f.at as usize;
    (cx.read(at + SEAT, 1) as u8, cx.read(at + OBJ, 4) as u32)
}

/// The decision's list: each mode with a candidate for every target.
pub(super) fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let me = targets::stack_obj(cx, f).slot;
    let by = by(cx, f);
    for m in 0..u32::from(ab.effect.modes) {
        let listed = mode_viable(cx, &ab.effect, m, me, by)?
            || gx_state::mutant::on("activate-mode-listed-without-target");
        if listed && !sink.push(code(class::CHOOSE, m)) {
            break;
        }
    }
    Ok(())
}

/// Answers the mode decision (CR 602.2b): the pick is written to the stack
/// object, the cursor moves to the mode's first target, and the frame goes
/// on to the announcement or the targets.
pub(super) fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    action: u32,
) -> Result<(), StepError> {
    let m = arg_of(action);
    let o = targets::stack_obj(cx, f);
    let by = by(cx, f);
    if class_of(action) != class::CHOOSE
        || m >= u32::from(ab.effect.modes)
        || !mode_viable(cx, &ab.effect, m, o.slot, by)?
    {
        return Err(StepError::OutOfRange);
    }
    // CR 700.2a: "that hasn't been chosen" remembers the choice, whatever becomes of the ability.
    mark_mode(cx, &ab.effect, by.1, m)?;
    write_mode(cx, o, MODE_TAG | 1u32 << m)?;
    // CR 700.17: the activator faces a dilemma.
    crate::trigger::dilemma::record(cx, by.0)?;
    let n = ab.effect.targets.len().min(8);
    let first = next(cx, ab, o, 0).unwrap_or(n);
    cx.set(f.at as usize + CURSOR, 1, first as u64)?;
    let to = if flex::any(ab) || xcost::announces(ab) {
        stage::ANNOUNCE
    } else {
        stage::TARGETS
    };
    cx.set_pc(f.at, to)
}

/// The first target index at or after `i` that the chosen mode of stack
/// object `o` owns (CR 700.2c), `None` past its last.
pub(super) fn next<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ab: &Ability<'_>,
    o: ObjRef,
    i: usize,
) -> Option<usize> {
    let prog = cx.env.derive.prog;
    modes::range_with(cx.g, prog, &ab.effect, o, false).next_from(i)
}
