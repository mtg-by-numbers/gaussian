//! `gx-core::control::cast::run`: the picks of an X-bounded target word past the
//! eight places the engine holds (CR 601.2c, 107.3a; design 05 "X-bounded target
//! word past eight places").
//!
//! A spell or ability whose `Program::run_word` is not 0 has one place for its
//! "X target" word (never decided: the cursor skips it) and, after its other places,
//! one pick per unit of the announced X: entries `start..start + X` of the targets
//! run, each decided with the word's spec, an earlier pick never offered again.
//! Every write names the run's whole count `start + X` (at most [`MAX_RUN`]).
//! [`enumerate`] and [`resume`] stand before `cast::enumerate` and `cast::resume`;
//! `activate::targets::picks` is the activated ability's twin (CR 602.2b).
//! Cost: a program with no run word (`Env::run_words` false) pays one bool test per
//! cast frame decision, targets stage and resolution; else a routine with no run word
//! pays one `Program::run_word` read there. [`recheck`] walks the picks on resolution
//! (CR 608.2b).

use gx_prog::spell::{Spell, Target};
use gx_state::event::{EmitStore, Event, EventKind as K, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::{
    CURSOR, Ctx, Decision, DecisionKind, FrameRef, GameStore, StepError, X_AT, candidates,
};
use crate::legal::{Sink, arg_of, class, class_of, code};
use crate::target;

const MAX_RUN: usize = stack_word::MAX_RUN;
const OBJECT: u32 = crate::legal::operand::OBJECT_BASE;

/// Where the run word's place and picks lie in the targets run.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Run {
    /// The word's own place, never decided.
    pub place: usize,
    /// The entry where the picks start (the body's places).
    pub start: usize,
    /// The run's count: `start` places and the X picks.
    pub total: usize,
}

/// How many picks a run starting at entry `start` holds at most.
pub(crate) fn room(start: usize) -> usize {
    // Engine point (CR 601.2c, 107.3): the old spread, the word held to the places
    // the others leave of eight (X at most `9 - start`).
    let end = if gx_state::mutant::on("x-run-capped-at-eight") {
        9
    } else {
        MAX_RUN
    };
    end.saturating_sub(start)
}

/// The run word of `routine`, whose frame is at `at`, given the announced X.
pub(crate) fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    routine: u16,
    at: usize,
) -> Option<Run> {
    if !cx.env.run_words {
        return None;
    }
    let prog = cx.env.derive.prog;
    let start = usize::from(prog.run_word(routine)).checked_sub(1)?;
    let place = (prog.target_counts(routine) & 0xff).trailing_zeros() as usize;
    let x = cx.read(at + X_AT, 2) as usize;
    let x = if super::count::ignores_max() {
        room(start)
    } else {
        x.min(room(start))
    };
    Some(Run {
        place,
        start,
        total: start + x,
    })
}

/// The picks entries `start..i` of stack object `o` hold.
fn taken<G: EmitStore + ?Sized>(
    g: &mut G,
    o: ObjRef,
    run: &Run,
    i: usize,
) -> ([u32; MAX_RUN], usize) {
    let mut out = [stack_word::UNCHOSEN; MAX_RUN];
    let r = g.regions();
    let Some((first, n)) = r
        .slots
        .get(usize::from(o.slot))
        .and_then(|s| stack_word::run(s.targets_at))
    else {
        return (out, 0);
    };
    let end = i.min(n).min(run.start + MAX_RUN);
    let mut k = 0;
    for e in run.start..end {
        if let (Some(t), Some(d)) = (r.targets.get(first + e), out.get_mut(k)) {
            *d = t.to_u32();
            k += 1;
        }
    }
    (out, k)
}

/// Lists the candidates of pick `i` of `run` (CR 601.2c): the word's legal
/// targets but those an earlier pick took.
pub(crate) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, run, i): (ObjRef, &Run, usize),
    (spec, by_source): (&Target, (u8, u32)),
    sink: &mut Sink,
) -> Result<(), StepError> {
    if super::count::done_early() {
        sink.push(candidates::upto::DONE);
    }
    let (t, n) = taken(cx.g, o, run, i);
    candidates::candidates(cx, spec, o.slot, by_source, |c| {
        let dup = t
            .iter()
            .take(n)
            .any(|&v| ObjRef::from_u32(v).slot as u32 + OBJECT == c);
        if !dup {
            sink.push(code(class::CHOOSE, c));
        }
        true
    })
}

/// Whether answer `v` for pick `i` of `run` repeats an earlier pick (CR 601.2c).
fn repeats<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, run, i): (ObjRef, &Run, usize),
    v: u32,
) -> bool {
    let (t, n) = taken(cx.g, o, run, i);
    t.iter().take(n).any(|&p| p == v)
}

/// The object `ObjRef` word the listed answer `a` names, never `skip` (CR 115.5).
pub(crate) fn object_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: u32,
    skip: u16,
) -> Result<u32, StepError> {
    let slot = a.checked_sub(OBJECT).ok_or(StepError::OutOfRange)?;
    if slot == u32::from(skip) {
        return Err(StepError::OutOfRange);
    }
    let incarnation =
        cx.g.regions()
            .slots
            .get(slot as usize)
            .map(|s| s.incarnation)
            .ok_or(StepError::OutOfRange)?;
    Ok(ObjRef {
        slot: slot as u16,
        incarnation,
    }
    .to_u32())
}

/// Answers pick `i` of `run` with `v`, once the caller judged it legal and not a
/// repeat: writes the entry with the run's whole count and moves the cursor on.
pub(crate) fn pick<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (at, cursor): (usize, usize),
    (o, run, i): (ObjRef, &Run, usize),
    (v, legal): (u32, bool),
) -> Result<(), StepError> {
    if !legal || repeats(cx, (o, run, i), v) {
        return Err(StepError::OutOfRange);
    }
    let b = cx.batch()?;
    let c = stack_word::c(stack_word::TARGETS, i as u8, run.total as u8);
    let ev = Event::new(K::StackWord, b)
        .with_a(o.to_u32())
        .with_b(v)
        .with_c(c);
    cx.emit_with(&ev, &[])?;
    cx.set(at + cursor, 1, i as u64 + 1)
}

/// The cast frame `f`'s pick, when its decision is one: the stack object, the spell,
/// its run and the cursor.
fn at_pick<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
    f: FrameRef,
) -> Option<(ObjRef, Spell<'p>, Run, usize)> {
    if f.pc != super::stage::TARGETS || !cx.env.run_words {
        return None;
    }
    let o = super::obj(cx, f);
    let prog = cx.env.derive.prog;
    let spell = super::spell_for(cx, prog, o.slot)?;
    let run = of(cx, spell.routine, f.at as usize)?;
    let i = cx.read(f.at as usize + CURSOR, 1) as usize;
    (i >= run.start).then_some((o, spell, run, i))
}

/// A cast frame's decision list: a pick of an X-bounded word at the targets stage,
/// else `cast::enumerate`.
pub(crate) fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    kind: DecisionKind,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if kind == DecisionKind::Choose
        && let Some((o, spell, run, i)) = at_pick(cx, f)
    {
        let spec = spell.targets.get(run.place).ok_or(StepError::OutOfRange)?;
        let by = super::controller(cx.g, o);
        return list(cx, (o, &run, i), (spec, (by, 0)), sink);
    }
    super::enumerate(cx, f, kind, sink)
}

/// Answers a cast frame's decision: a pick of an X-bounded word at the targets
/// stage, else `cast::resume`.
pub(crate) fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    d: Decision,
    action: u32,
) -> Result<(), StepError> {
    if class_of(action) == class::CHOOSE
        && let Some((o, spell, run, i)) = at_pick(cx, f)
    {
        let v = object_of(cx, arg_of(action), o.slot)?;
        let spec = *spell.targets.get(run.place).ok_or(StepError::OutOfRange)?;
        let (by, colours) = (
            super::controller(cx.g, o),
            target::source_colours(cx, o.to_u32())?,
        );
        let legal = target::legal(cx, &spec, v, (by, o.to_u32()), colours)?;
        return pick(cx, (f.at as usize, CURSOR), (o, &run, i), (v, legal));
    }
    super::resume(cx, f, d, action)
}

/// Rechecks the picks of `spell`'s run word on stack object `o` as it resolves (CR
/// 608.2b): a pick no longer a legal target is written out of the run (`UNCHOSEN`), so
/// `RUN_WORD` skips it. Returns the legal and the chosen picks, which count with the
/// places' in the "every target illegal" test.
pub(crate) fn recheck<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, spell): (ObjRef, &Spell<'_>),
    by: (u8, u32),
    colours: u8,
) -> Result<(usize, usize), StepError> {
    if !cx.env.run_words {
        return Ok((0, 0));
    }
    let prog = cx.env.derive.prog;
    let Some(start) = usize::from(prog.run_word(spell.routine)).checked_sub(1) else {
        return Ok((0, 0));
    };
    let place = (prog.target_counts(spell.routine) & 0xff).trailing_zeros() as usize;
    let spec = spell.targets.get(place).ok_or(StepError::OutOfRange)?;
    let (ts, n) = super::targets_run(cx.g, o);
    let (mut live, mut chosen) = (0, 0);
    for (e, &v) in ts.iter().enumerate().take(n).skip(start) {
        if v == stack_word::UNCHOSEN {
            continue;
        }
        chosen += 1;
        // Engine point (CR 608.2b): a pick that is still an object is never rechecked.
        if gx_state::mutant::on("x-run-picks-not-rechecked")
            || target::legal_from(cx, spec, v, by, colours, o.to_u32())?
        {
            live += 1;
            continue;
        }
        let c = stack_word::c(stack_word::TARGETS, e as u8, n as u8);
        let ev = Event::new(K::StackWord, cx.batch()?).with_a(o.to_u32());
        cx.emit_with(&ev.with_b(stack_word::UNCHOSEN).with_c(c), &[])?;
    }
    Ok((live, chosen))
}
