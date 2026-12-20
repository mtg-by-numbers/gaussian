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
//!
//! An "up to X target" or "any number of target" word's run is [`Run::open`] (no X
//! minimum): each pick lists `DONE`, which ends the word and leaves the rest of the run
//! unchosen (CR 601.2c, 115.1d). Under no X maximum ("any number") the run's count is
//! fixed at its first write: the count of a run already written, else `start` plus the
//! word's candidates, at most [`MAX_RUN`] ([`sized`]).
//!
//! A word whose number is read from the game (`Program::trigger_count` at the word's place)
//! is open too, and its run is sized by that number as well: read once, before the first
//! pick is written (CR 601.2c, 602.2b, 603.3d; [`read_cap`]). A triggered ability's run
//! ([`of_ability`], no X) is picked at its `TriggerOrder` frame (`trigger::run`).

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
    /// The run's count: `start` places and the most picks.
    pub total: usize,
    /// Whether `DONE` ends the picks: the word has no X minimum (CR 601.2c).
    pub open: bool,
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

/// The run word's own place, given the count mask and where its picks start: the place X
/// bounds, else (an "any number" word has no count bit) the place before the picks.
fn place_of(counts: u16, start: usize) -> Option<usize> {
    match counts & 0xff {
        0 => start.checked_sub(1),
        m => Some(m.trailing_zeros() as usize),
    }
}

/// The run word of `routine`, whose frame is at `at`, given the announced X.
pub(crate) fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    routine: u16,
    at: usize,
) -> Option<Run> {
    of_at(cx, routine, Some(at))
}

/// [`of`] with X read from the frame at `at`, or none: a triggered ability announces no
/// X (CR 603.3d), and its run word has no X bit.
fn of_at<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    routine: u16,
    at: Option<usize>,
) -> Option<Run> {
    if !cx.env.run_words {
        return None;
    }
    let prog = cx.env.derive.prog;
    let start = usize::from(prog.run_word(routine)).checked_sub(1)?;
    let counts = prog.target_counts(routine);
    let place = place_of(counts, start)?;
    let x = at.map_or(0, |at| cx.read(at + X_AT, 2) as usize);
    let x = if super::count::ignores_max() || counts >> place & 1 == 0 {
        room(start)
    } else {
        x.min(room(start))
    };
    Some(Run {
        place,
        start,
        total: start + x,
        // Engine point (CR 601.2c, 115.1d): an open word offers no `DONE`.
        open: counts >> (8 + place) & 1 == 0 && !gx_state::mutant::on("open-run-offers-no-done"),
    })
}

/// `run` of `spell` on stack object `o` with its count fixed (CR 601.2c, 115.1d): a word X
/// bounds keeps `start + X`; else the count of the run already written (a run keeps the
/// count it was allocated with), else `start` and the word's candidates, at most [`room`]
/// and at most the number the word reads from the game ([`read_cap`]). `ability`: `o` is
/// an activated or triggered ability.
fn sized<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, spell, ability): (ObjRef, &Spell<'_>, bool),
    mut run: Run,
) -> Result<Run, StepError> {
    let prog = cx.env.derive.prog;
    if prog.target_counts(spell.routine) >> run.place & 1 != 0 || super::count::ignores_max() {
        return Ok(run);
    }
    let r = cx.g.regions();
    if let Some((_, n)) = r
        .slots
        .get(usize::from(o.slot))
        .and_then(|s| stack_word::run(s.targets_at))
    {
        run.total = n.max(run.start);
        return Ok(run);
    }
    let spec = spell.targets.get(run.place).ok_or(StepError::OutOfRange)?;
    let by = super::controller(cx.g, o);
    let most = read_cap(cx, (o, by), (spell, ability), run.place)?.min(room(run.start));
    let mut have = 0usize;
    if most > 0 {
        candidates::candidates(cx, spec, o.slot, (by, 0), |c| {
            have += usize::from(c != OBJECT + u32::from(o.slot));
            have < most
        })?;
    }
    // Engine point (CR 601.2c, 115.1d): the old cap, the word held to the eight places.
    if gx_state::mutant::on("any-number-run-held-to-eight") {
        have = have.min(8usize.saturating_sub(run.place));
    }
    run.total = run.start + have;
    Ok(run)
}

/// The most picks the number `spell`'s word at `place` reads from the game allows (CR
/// 601.2c, 602.2b, 603.3d): the count ops run once under stack object `o`'s context, as
/// the run is sized before its first pick is written; unbounded when the word reads none.
fn read_cap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, by): (ObjRef, u8),
    (spell, ability): (&Spell<'_>, bool),
    place: usize,
) -> Result<usize, StepError> {
    let prog = cx.env.derive.prog;
    match prog.trigger_count(spell.routine) {
        // Engine point (CR 601.2c, 603.3d): the read number never bounds the run.
        Some(read)
            if usize::from(read.start) == place
                && !gx_state::mutant::on("run-read-count-ignored") =>
        {
            super::super::trigger::count::read_count(cx, (o, by), (ability, spell), read)
        }
        _ => Ok(usize::MAX),
    }
}

/// The run word of `spell` on stack object `o`, whose cast frame is at `at`, with its
/// count fixed ([`of`], [`sized`]).
pub(crate) fn of_obj<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, spell): (ObjRef, &Spell<'_>),
    at: usize,
) -> Result<Option<Run>, StepError> {
    match of(cx, spell.routine, at) {
        Some(run) => sized(cx, (o, spell, false), run).map(Some),
        None => Ok(None),
    }
}

/// [`of_obj`] for an ability's stack object `o`: an activated ability's, whose frame is at
/// `Some(at)`, or a triggered ability's (`None`: no X, CR 603.3d).
pub(crate) fn of_ability<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, effect): (ObjRef, &Spell<'_>),
    at: Option<usize>,
) -> Result<Option<Run>, StepError> {
    match of_at(cx, effect.routine, at) {
        Some(run) => sized(cx, (o, effect, true), run).map(Some),
        None => Ok(None),
    }
}

/// Whether `run`'s picks stop before the next (CR 601.2c, 601.2f, 118.9d): an open word
/// takes no target whose per-target cost would leave the cast unpayable, as a place does.
pub(crate) fn stops<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, spell): (ObjRef, &Spell<'_>),
    run: &Run,
) -> Result<bool, StepError> {
    Ok(run.open && super::per_target::capped(cx, f, spell, o)?)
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
    // CR 601.2c, 115.1d: an "up to X" or "any number" word may stop at any pick.
    if run.open || super::count::done_early() {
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
    write(cx, (o, run, i), (v, legal))?;
    cx.set(at + cursor, 1, i as u64 + 1)
}

/// [`pick`]'s write, for a frame that keeps its own cursor (a trigger's pc): refuses an
/// illegal pick or a repeat, else writes entry `i` with the run's whole count.
pub(crate) fn write<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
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
    Ok(())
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
    let run = of_obj(cx, (o, &spell), f.at as usize).ok()??;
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
        if stops(cx, f, (o, &spell), &run)? {
            sink.push(candidates::upto::DONE);
            return Ok(());
        }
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
    // CR 601.2c, 115.1d: `DONE` ends an open word's picks; the rest stay unchosen.
    if action == candidates::upto::DONE
        && let Some((_, _, run, _)) = at_pick(cx, f)
        && (run.open || super::count::done_early())
    {
        return cx.set(f.at as usize + CURSOR, 1, run.total as u64);
    }
    if class_of(action) == class::CHOOSE
        && let Some((o, spell, run, i)) = at_pick(cx, f)
    {
        if stops(cx, f, (o, &spell), &run)? {
            return Err(StepError::OutOfRange);
        }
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
    let place = place_of(prog.target_counts(spell.routine), start).ok_or(StepError::OutOfRange)?;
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
