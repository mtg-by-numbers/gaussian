//! `gx-core::control::activate::targets::picks`: the picks of an activated ability's
//! "X target" run word (CR 601.2c, 602.2b, 107.3a; design 05 "X-bounded target word
//! past eight places"), the twin of `cast::run`'s spell side.
//!
//! The word's own place is never decided: [`pending`] moves the cursor past it,
//! and the X picks follow the other places, each listed by `cast::run::list` and
//! written by `cast::run::pick`. Cost: a program with no run word (`Env::run_words`
//! false) pays one bool test per target decision; else a routine with no run word
//! pays one `Program::run_word` read there.
//!
//! An "up to X", "any number" or read word's run is open (#4344): it is sized as a
//! spell's is (`cast::run::of_ability`), each pick lists `DONE`, and `DONE` ends the
//! word, leaving the rest of the run unchosen (CR 601.2c, 602.2b, 115.1d).

use gx_prog::spell::Target;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::super::cast::candidates::upto;
use super::super::super::cast::count;
use super::super::super::cast::run::{self, Run};
use super::super::super::{Ctx, DecisionKind, FrameRef, GameStore, StepError};
use super::{CURSOR, OBJ, SEAT, stack_obj};
use crate::legal::{Sink, arg_of, class, class_of};
use crate::target;

/// A pick: the word's spec, the ability's stack object, its run, the cursor, and
/// the (seat, source) that activated it.
type Pick = (Target, ObjRef, Run, usize, (u8, u32));

/// The frame's run word, when the ability has one: its routine's run at frame `at`,
/// with its count fixed. An X past the run's room is a counted capacity stall (D6).
fn run_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Option<Run>, StepError> {
    if !cx.env.run_words {
        return Ok(None);
    }
    let Some(ab) = super::super::frame_ability(cx, f) else {
        return Ok(None);
    };
    let o = stack_obj(cx, f);
    run::of_ability(cx, (o, &ab.effect), Some(f.at as usize))
}

/// Whether the ability's targets are still to be chosen, given the cursor `i` and
/// the frame's `n` places: with a run word, the cursor steps past the word's own
/// place and the picks run to the run's whole count (CR 601.2c, 107.3a).
pub(super) fn pending<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (i, n): (usize, usize),
) -> Result<bool, StepError> {
    let Some(r) = run_of(cx, f)? else {
        return Ok(i < n);
    };
    let i = if i == r.place {
        cx.set(f.at as usize + CURSOR, 1, i as u64 + 1)?;
        i + 1
    } else {
        i
    };
    if i < r.total {
        return Ok(true);
    }
    // CR 601.2c: an open run full with a candidate left grows, as a spell's does.
    let Some(ab) = super::super::frame_ability(cx, f) else {
        return Ok(false);
    };
    let at = f.at as usize;
    let by = (cx.read(at + SEAT, 1) as u8, cx.read(at + OBJ, 4) as u32);
    let o = stack_obj(cx, f);
    run::grows(cx, (o, &ab.effect, true), (&r, i), by)
}

/// The frame's pick, when its decision is one.
fn at_pick<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<Pick> {
    if f.pc != super::super::stage::TARGETS {
        return None;
    }
    let r = run_of(cx, f).ok()??;
    let at = f.at as usize;
    let i = cx.read(at + CURSOR, 1) as usize;
    if i < r.start {
        return None;
    }
    let spec = *super::super::frame_ability(cx, f)?
        .effect
        .targets
        .get(r.place)?;
    let by = (cx.read(at + SEAT, 1) as u8, cx.read(at + OBJ, 4) as u32);
    Some((spec, stack_obj(cx, f), r, i, by))
}

/// Lists pick `i` of the run (CR 601.2c): `Some` when the decision is a pick.
pub(super) fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    kind: DecisionKind,
    sink: &mut Sink,
) -> Option<Result<(), StepError>> {
    if kind != DecisionKind::Choose {
        return None;
    }
    let (spec, o, r, i, by) = at_pick(cx, f)?;
    Some(run::list(cx, (o, &r, i), (&spec, by), sink))
}

/// Answers pick `i` of the run with `action` (CR 601.2c): `Some` when the decision
/// is a pick.
pub(super) fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Option<Result<(), StepError>> {
    let p = at_pick(cx, f)?;
    // CR 601.2c, 115.1d: `DONE` ends an open word's picks; the rest stay unchosen.
    if action == upto::DONE && (p.2.open || count::done_early()) {
        return Some(cx.set(f.at as usize + CURSOR, 1, p.2.total as u64));
    }
    if class_of(action) != class::CHOOSE {
        return None;
    }
    Some(answer(cx, f, p, arg_of(action)))
}

/// Writes the object listed as `a` as pick `i`, once it is a legal target not
/// picked before (CR 601.2c, 115.3).
fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (spec, o, r, i, (seat, src)): Pick,
    a: u32,
) -> Result<(), StepError> {
    let v = crate::control::cast::candidates::answered(cx, a, o.slot)?;
    let colours = target::source_colours(cx, src)?;
    // CR 115.3, 607.5: a spec that reads the earlier targets or what is linked to the ability reads them
    // off the stack object.
    let named = spec.filter.needs & gx_prog::filter::needs::TARGETS != 0;
    let q = if named || spec.filter.reads_linked() {
        o.to_u32()
    } else {
        src
    };
    let legal = target::legal_from(cx, &spec, v, (seat, src), colours, q)?;
    run::pick(cx, (f.at as usize, CURSOR), (o, &r, i), (v, legal))
}
