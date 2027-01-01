//! `gx-core::control::trigger::run`: the picks of a triggered ability's run word past
//! the eight places, chosen as it is put on the stack (CR 603.3d, 601.2c, 115.1d; design
//! 05 "X-bounded target word past eight places"), the twin of `cast::run`'s spell side and
//! `activate::targets::picks`.
//!
//! A trigger's run word is an "any number of target" word, or an "up to N target" word
//! whose N is read from the game (`Program::trigger_count`): both are open, so each pick
//! lists `DONE`, which ends the word (CR 601.2c). A word of exactly N targets, N read, lists no
//! `DONE`, and with fewer to choose the ability is removed (`cast::run::short`). The run is sized before its first pick
//! is written (`cast::run::of_ability`): its candidates, at most the read N, at most 32, and
//! it grows past that when it is full (`cast::run::grows`). The word's own place is never
//! decided: the `TriggerOrder` frame's pc steps past it, then holds `targets::BASE` plus
//! the pick's entry in the run, each pick listed by `cast::run::list` and written by
//! `cast::run::write`.
//!
//! Cost: a program with no run word (`Env::run_words` false) pays one bool test per
//! target stage, list and answer; else a routine with no run word pays one
//! `Program::run_word` read there.

use gx_prog::spell::Trigger;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::cast::candidates::{total, upto};
use super::super::cast::count;
use super::super::cast::run::{self, Run};
use super::targets::{BASE, Stage};
use super::{Ctx, FrameRef, GameStore, StepError};
use crate::legal::{Sink, arg_of, class, class_of};
use crate::target;

/// The top stack object of a trigger frame: the object, its controller (with its
/// source) and its trigger.
pub(super) type Top<'a, 'p> = (ObjRef, (u8, u32), &'a Trigger<'p>);

/// The trigger's run word, sized, when it has one.
fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, _, t): Top<'_, '_>,
) -> Result<Option<Run>, StepError> {
    if !cx.env.run_words {
        return Ok(None);
    }
    if t.effect.modes != 0 && super::super::cast::modes::word_unchosen(cx, o, &t.effect) {
        return Ok(None);
    }
    let mut r = run::of_ability(cx, (o, &t.effect), None)?;
    // Engine point (CR 603.3d, 601.2c): the old cap, a trigger's word held to the eight
    // places the spread had.
    if let Some(r) = r
        .as_mut()
        .filter(|_| gx_state::mutant::on("trigger-run-held-to-eight"))
    {
        r.total = r.total.min(r.start + 8usize.saturating_sub(r.place));
    }
    Ok(r)
}

/// The count a write to the trigger's targets run names (CR 601.2c, 603.3d): its run
/// word's whole count, so a place chosen before the picks allocates the whole run; else
/// `n`, the places (`cast::run::whole`). A program with no run word pays one bool test.
pub(super) fn whole<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    top: Top<'_, '_>,
    n: u8,
) -> Result<u8, StepError> {
    Ok(of(cx, top)?.map_or(n, |r| r.total as u8))
}

/// The stage at target `i` when the trigger has a run word and `i` is its place or a
/// pick: the place is skipped, a pick is asked, and past the last pick the targets end
/// (`done`). `None` for any other target.
pub(super) fn stage<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    top: Top<'_, '_>,
    i: usize,
    done: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>) -> Result<Stage, StepError>,
) -> Result<Option<Stage>, StepError> {
    let Some(r) = of(cx, top)? else {
        return Ok(None);
    };
    if i == r.place {
        cx.set_pc(f.at, BASE + i as u16 + 1)?;
        return Ok(Some(Stage::Moved));
    }
    if i < r.start {
        return Ok(None);
    }
    // CR 603.3d, 601.2c: a word of exactly so many targets needs them all.
    if !r.open && i <= r.total {
        let (o, by, t) = top;
        let spec = *t.effect.targets.get(r.place).ok_or(StepError::OutOfRange)?;
        if run::short(cx, (o, &r, i), (&spec, by))?
            && !gx_state::mutant::on("trigger-exact-number-short")
        {
            return super::targets::removed(cx, f, o).map(Some);
        }
    }
    if i >= r.total {
        // CR 601.2c, 603.3d: an open run full with a candidate left grows and asks on.
        let (o, by, t) = top;
        if run::grows(cx, (o, &t.effect, true), (&r, i), by)? {
            return Ok(Some(Stage::Moved));
        }
        return done(cx).map(Some);
    }
    // CR 601.2c, 603.3d: a total that leaves no candidate ends an open word unasked, as it ends a spell's.
    if r.open
        && total::run_asks(cx, (top.0, r.place))
        && upto::only_done(|sink| enumerate(cx, top, i, sink).unwrap_or(Ok(())))?
    {
        cx.set_pc(f.at, BASE + r.total as u16)?;
        return Ok(Some(Stage::Moved));
    }
    // CR 601.2c, 603.3d: an open word always has `DONE`, another a target left, so the pick is asked.
    Ok(Some(Stage::Ask(top.1.0)))
}

/// Lists pick `i` of the trigger's run (CR 601.2c): `Some` when the decision is one.
pub(super) fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    top: Top<'_, '_>,
    i: usize,
    sink: &mut Sink,
) -> Option<Result<(), StepError>> {
    let r = match of(cx, top) {
        Ok(Some(r)) if i >= r.start => r,
        Ok(_) => return None,
        Err(e) => return Some(Err(e)),
    };
    let (o, by, t) = top;
    let spec = t.effect.targets.get(r.place)?;
    Some(run::list(cx, (o, &r, i), (spec, by), sink))
}

/// Answers pick `i` of the trigger's run with `action` (CR 601.2c, 603.3d): `DONE` ends
/// an open word, a legal target not picked before is written and the pc moves on.
/// `Some` when the decision is a pick.
pub(super) fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    top: Top<'_, '_>,
    action: u32,
) -> Option<Result<(), StepError>> {
    let i = usize::from(f.pc.checked_sub(BASE)?);
    let r = match of(cx, top) {
        Ok(Some(r)) if i >= r.start => r,
        Ok(_) => return None,
        Err(e) => return Some(Err(e)),
    };
    Some(answer(cx, f, top, (&r, i), action))
}

/// [`resume`]'s answer to pick `i` of run `r`.
fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, by, t): Top<'_, '_>,
    (r, i): (&Run, usize),
    action: u32,
) -> Result<(), StepError> {
    // CR 601.2c, 115.1d: `DONE` ends an open word's picks; the rest stay unchosen.
    if action == upto::DONE && (r.open || count::done_early()) {
        return cx.set_pc(f.at, BASE + r.total as u16);
    }
    if class_of(action) != class::CHOOSE || i >= r.total {
        return Err(StepError::OutOfRange);
    }
    let v = crate::control::cast::candidates::answered(cx, arg_of(action), o.slot)?;
    let spec = *t.effect.targets.get(r.place).ok_or(StepError::OutOfRange)?;
    // CR 702.16b, 702.11d: the stack object's colours and types.
    let colours = target::stack_colours(cx, o.to_u32())?;
    let legal = target::legal_from(cx, &spec, v, by, colours, o.to_u32())?;
    run::write(cx, (o, r, i), (v, legal))?;
    cx.set_pc(f.at, f.pc + 1)
}
