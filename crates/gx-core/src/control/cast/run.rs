//! `gx-core::control::cast::run`: the picks of an X-bounded target word past the
//! eight places the engine holds (CR 601.2c, 107.3a; design 05 "X-bounded target
//! word past eight places").
//!
//! A spell or ability whose `Program::run_word` is not 0 has one place for its
//! "X target" word (never decided: the cursor skips it) and, after its other places,
//! one pick per unit of the announced X: entries `start..start + X` of the targets
//! run, each decided with the word's spec, an earlier pick never offered again.
//! Every write names the run's whole count `start + X` (at most [`MAX_TARGETS`]).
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
//! An open run is allocated with at most [`MAX_RUN`] entries and grows when it is full with a
//! candidate left ([`grows`]), up to [`MAX_TARGETS`], so a word with many candidates and few
//! picks takes no more of the pool than it did. A run a spell divides over grows up to
//! [`divide::MAX_SHARES`], the entries that have room for a share.
//!
//! A word a spell divides an amount over is open, and its run is sized by that amount as
//! well: each pick takes at least 1 (CR 601.2d; `divide::run_cap`), and each chosen pick is
//! asked its share after the picks (`divide::next`).
//!
//! A word whose number is read from the game (`Program::trigger_count` at the word's place)
//! is open too, and its run is sized by that number as well: read once, before the first
//! pick is written (CR 601.2c, 602.2b, 603.3d; [`read_cap`]). A triggered ability's run
//! ([`of_ability`], no X) is picked at its `TriggerOrder` frame (`trigger::run`).
//!
//! New targets for a stack object already on the stack (a copy's, CR 707.10c, or a
//! changed target's, 115.7a) walk the run as written, to its last chosen pick ([`Run::keep`]):
//! the number of targets is the one chosen (707.10), so no pick is open and an unchosen
//! entry stays unchosen. Each pick may keep the target it has: listed while legal, else
//! kept by `DONE`, as at a place (`cast::resolving::list_keeping`). A change never leaves a
//! later pick with no answer (CR 115.3): a pick with a target no longer legal is kept when
//! a change would take the last target a displaced later pick could move to ([`must_keep`]).
//! A copy's places of one word take the same rule (`cast::resolving::place_must_keep`).
//!
//! An "X target" word's X past [`most`], or an "up to X" or "any number" run of that size
//! full with a candidate left, is a counted capacity stall (D6; `Capacity::Pool`), never a
//! shorter run; so is a run the targets pool has no piece for.

use gx_prog::filter::needs;
use gx_prog::spell::{Spell, Target};
use gx_state::event::{EmitStore, Event, EventKind as K, stack_word};
use gx_state::journal::{Capacity, CapacityExceeded, FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::Program;

use super::candidates::total;
use super::costmods::taxed::{Set, holds, number};
use super::{
    CURSOR, Ctx, Decision, DecisionKind, FrameRef, GameStore, StepError, X_AT, candidates, divide,
    flag,
};
use crate::legal::{Sink, arg_of, class, class_of, code};
use crate::target;

const MAX_RUN: usize = stack_word::MAX_RUN;
const MAX_TARGETS: usize = stack_word::MAX_TARGETS;
/// The entries an open run grows by at once, at most.
const GROW: usize = 32;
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
    /// Whether the picks are new targets for a run already chosen (CR 707.10c, 115.7a):
    /// each may keep the target it has.
    pub keep: bool,
    /// Whether one of the picks before took another target than it had ([`flag::TARGET_CHANGED`], CR 115.7d).
    pub changed: bool,
    /// Whether the one target has to become another ([`flag::MUST_CHANGE`], CR 115.7a): what it has is no answer.
    pub must: bool,
    /// The most picks the announced X allows (CR 601.2c), `usize::MAX` when none bounds
    /// the word: an open run full below it with a candidate left grows ([`grows`]). Of a word of
    /// exactly as many targets as a number read from the game, that number until the run is written.
    pub x: usize,
}

/// How many picks an open run starting at entry `start` is allocated with at most.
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

/// How many picks a run starting at entry `start` holds at most.
fn most(start: usize) -> usize {
    match room(start) {
        r if r < MAX_RUN.saturating_sub(start) => r,
        _ => MAX_TARGETS.saturating_sub(start),
    }
}

/// How many picks X is offered for in X window `w` (64 values from `64 * w`) of a run
/// starting at `start`: every candidate, counted to the window's end. An X past [`most`]
/// is a counted stall once announced ([`of`]), never a value left out (D6).
pub(crate) fn offered(start: usize, w: u16) -> usize {
    // The old spread's engine point holds `room` to eight places: X is offered no further.
    let room = room(start);
    if room < MAX_RUN.saturating_sub(start) {
        return room;
    }
    usize::from(w) * 64 + 64
}

/// The capacity stall of a run that needs `need` entries and holds `free` (D6).
fn full(need: usize, free: usize) -> StepError {
    StepError::Stall(CapacityExceeded {
        what: Capacity::Pool,
        need: need as u32,
        free: free as u32,
    })
}

/// The run word's own place, given the routine's metadata and where its picks start: the place X
/// bounds, else the `trigger_count` start, else a 1-place `TargetTotal`, else the place before the picks.
pub(super) fn place_of(prog: &dyn Program, routine: u16, start: usize) -> Option<usize> {
    let counts = prog.target_counts(routine);
    if counts & 0xff != 0 {
        return Some((counts & 0xff).trailing_zeros() as usize);
    }
    if let Some(r) = prog.trigger_count(routine) {
        return Some(usize::from(r.start));
    }
    if let Some(t) = prog
        .target_totals(routine)
        .iter()
        .find(|t| t.mask.is_power_of_two())
    {
        return Some(t.mask.trailing_zeros() as usize);
    }
    start.checked_sub(1)
}

/// The run word of `routine`, whose frame is at `at`, given the announced X: an X past
/// what the run holds ([`most`]) is a counted capacity stall (D6).
pub(crate) fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    routine: u16,
    at: usize,
) -> Result<Option<Run>, StepError> {
    of_at(cx, routine, Some(at))
}

/// [`of`] with X read from the frame at `at`, or none: a triggered ability announces no
/// X (CR 603.3d), and its run word has no X bit.
fn of_at<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    routine: u16,
    at: Option<usize>,
) -> Result<Option<Run>, StepError> {
    if !cx.env.run_words {
        return Ok(None);
    }
    let prog = cx.env.derive.prog;
    let Some(start) = usize::from(prog.run_word(routine)).checked_sub(1) else {
        return Ok(None);
    };
    let counts = prog.target_counts(routine);
    let Some(place) = place_of(prog, routine, start) else {
        return Ok(None);
    };
    let x = at.map_or(0, |at| cx.read(at + X_AT, 2) as usize);
    let bounded = !super::count::ignores_max() && counts >> place & 1 != 0;
    let read = prog.trigger_count(routine);
    let exact = counts >> (8 + place) & 1 != 0
        || read.is_some_and(|r| r.exact && usize::from(r.start) == place);
    // CR 601.2c: an "up to X" word takes any number of targets from 0 to X, so any X
    // is cast; only a word that needs X targets cannot be past what a run holds.
    if bounded && exact && x > most(start) {
        return Err(full(start + x, start + most(start)));
    }
    let x = if bounded { x } else { usize::MAX };
    let picks = if bounded && exact {
        x
    } else {
        x.min(room(start))
    };
    Ok(Some(Run {
        place,
        start,
        total: start + picks,
        // Engine point (CR 601.2c, 115.1d): an open word offers no `DONE`.
        open: !exact && !gx_state::mutant::on("open-run-offers-no-done"),
        keep: false,
        changed: false,
        must: false,
        x,
    }))
}

/// `run` of stack object `o` as its new targets walk it (CR 707.10, 707.10c, 115.7a): to
/// its last chosen pick, none open, each keeping the target it has unless changed.
fn chosen<G: EmitStore + ?Sized>(g: &mut G, o: ObjRef, mut run: Run) -> Run {
    let (ts, n) = super::targets_run(g, o);
    let last = ts
        .iter()
        .take(n)
        .rposition(|&v| v != stack_word::UNCHOSEN)
        .map_or(0, |e| e + 1);
    run.total = last.max(run.start);
    run.open = false;
    run.keep = true;
    run
}

/// `run` of `spell` on stack object `o` with its count fixed (CR 601.2c, 115.1d): a word that
/// needs X targets keeps `start + X`; else the count of the run already written (what it was
/// allocated with, or grew to), else, when no X bounds the word, `start` and the word's candidates, at most [`room`]
/// and at most the number the word reads from the game ([`read_cap`]). `ability`: `o` is
/// an activated or triggered ability.
fn sized<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, spell, ability): (ObjRef, &Spell<'_>, bool),
    mut run: Run,
) -> Result<Run, StepError> {
    // CR 601.2d: a share is kept for each entry.
    if spell.divide != 0 && run.total > divide::MAX_SHARES {
        return Err(full(run.total, divide::MAX_SHARES));
    }
    let bounded = run.x != usize::MAX;
    if super::count::ignores_max() || bounded && run.total == run.start + run.x {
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
    if bounded {
        return Ok(run);
    }
    let spec = spell.targets.get(run.place).ok_or(StepError::OutOfRange)?;
    let by = super::controller(cx.g, o);
    // CR 601.2d: a word an amount is divided over takes no more picks than the amount.
    let read = read_cap(cx, (o, by), (spell, ability), run.place)?;
    // CR 601.2c, 603.3d: exactly the number read, whatever there is to choose ([`short`]).
    if !run.open && read != usize::MAX {
        run.x = read;
        run.total = run.start + read.min(most(run.start));
        return Ok(run);
    }
    let most = read.min(room(run.start)).min(divide::run_cap(spell));
    let mut have = 0usize;
    // CR 601.2c: the run is sized before any place is chosen, so a word that reads an
    // earlier place counts its candidates for the choice there that leaves it the most.
    if most > 0 && spec.filter.needs & needs::TARGETS != 0 {
        have = candidates::feasible::joint::most(
            cx,
            (spell.targets, run.place),
            (o.slot, (by, 0)),
            most,
        )?;
    } else if most > 0 {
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

/// Whether fewer targets are left than the picks from `i` on of `run`, a trigger's word of exactly as
/// many targets as a number read: the ability is then removed (CR 603.3d, 601.2c). Enough of them for
/// more picks than a run holds is a counted stall (D6).
pub(crate) fn short<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, run, i): (ObjRef, &Run, usize),
    (spec, by_source): (&Target, (u8, u32)),
) -> Result<bool, StepError> {
    if run.open {
        return Ok(false);
    }
    let all = match run.x {
        usize::MAX => run.total - run.start,
        x => x,
    };
    let need = all.saturating_sub(i - run.start);
    let t = taken_codes(cx.g, o, run, i);
    let mut have = 0usize;
    if need > 0 {
        candidates::candidates(cx, spec, o.slot, by_source, |c| {
            let own = c == OBJECT + u32::from(o.slot);
            have += usize::from(!own && !t.contains(&c));
            have < need
        })?;
    }
    if have >= need && all > most(run.start) {
        return Err(full(run.start + all, run.start + most(run.start)));
    }
    Ok(have < need)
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
        Some(read) if usize::from(read.start) == place => {
            super::super::trigger::count::read_count(cx, (o, by), (ability, spell), read)
        }
        _ => Ok(usize::MAX),
    }
}

/// How often, at most `n` times, a spell whose run word takes exactly a number read from the game may be
/// kicked with the targets there are (CR 601.2b, 601.2c, 702.33c): each time asks for one target more.
pub(super) fn kicks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, seat): (ObjRef, u8),
    spell: &Spell<'_>,
    n: u8,
) -> Result<u8, StepError> {
    let prog = cx.env.derive.prog;
    let exact = cx.env.run_words && prog.trigger_count(spell.routine).is_some_and(|r| r.exact);
    // Engine point (CR 601.2c, wrong): the kicks are offered whatever targets there are.
    if n == 0 || !exact || gx_state::mutant::on("kicks-past-the-targets") {
        return Ok(n);
    }
    let Some(run) = of_at(cx, spell.routine, None)? else {
        return Ok(n);
    };
    let spec = spell.targets.get(run.place).ok_or(StepError::OutOfRange)?;
    let least = read_cap(cx, (o, seat), (spell, false), run.place)?;
    let most = least.saturating_add(usize::from(n));
    let mut have = 0usize;
    candidates::candidates(cx, spec, o.slot, (seat, 0), |c| {
        have += usize::from(c != OBJECT + u32::from(o.slot));
        have < most
    })?;
    Ok(n.min(have.saturating_sub(least) as u8))
}

/// The most targets the run word of `spell` allows as `seat` puts it on the stack, stack object `o`, in the
/// frame at `at` that announces an X (`None`: a triggered ability; `ability`: any ability): the announced X or the number it reads from the game, whatever a run holds; 0
/// when nothing bounds the word. It is the amount a [`gx_prog::spell::DIVIDE_WORD`] spell or ability divides
/// (CR 601.2c, 601.2d, 602.2b, 603.3d).
pub(super) fn allowed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, seat): (ObjRef, u8),
    (spell, ability): (&Spell<'_>, bool),
    at: Option<usize>,
) -> Result<u16, StepError> {
    let Some(run) = of_at(cx, spell.routine, at)? else {
        return Ok(0);
    };
    let n = read_cap(cx, (o, seat), (spell, ability), run.place)?.min(run.x);
    // Engine point (CR 601.2d): wrong, the amount is held to the eight places of a target word.
    if gx_state::mutant::on("divided-amount-held-to-eight") {
        return Ok(n.min(8) as u16);
    }
    Ok(if n == usize::MAX {
        0
    } else {
        u16::try_from(n).unwrap_or(u16::MAX)
    })
}

/// The run word of `spell` on stack object `o`, whose cast frame is at `at`, with its
/// count fixed ([`of`], [`sized`]); none when its mode was not chosen (`modes::word_unchosen`).
pub(crate) fn of_obj<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, spell): (ObjRef, &Spell<'_>),
    at: usize,
) -> Result<Option<Run>, StepError> {
    // CR 700.2c: only the chosen modes' targets are chosen, so the word of a mode left
    // unchosen has no picks, whatever X is.
    if spell.modes > 0 && cx.env.run_words && super::modes::word_unchosen(cx, o, spell) {
        return Ok(None);
    }
    let Some(run) = of(cx, spell.routine, at)? else {
        return Ok(None);
    };
    // Engine point (CR 707.10c): new targets read the run as a cast would, so a copy's
    // X picks are never reached and an "any number" copy walks its unchosen entries.
    let fl = cx.read(at + super::FLAGS, 1) as u8;
    if fl & flag::NEW_TARGETS != 0 && !gx_state::mutant::on("copy-run-picks-unread") {
        let mut run = chosen(cx.g, o, run);
        run.changed = fl & flag::TARGET_CHANGED != 0;
        run.must = fl & flag::MUST_CHANGE != 0;
        // Engine point (CR 707.10c, 601.2c): a copy asks only its first eight picks.
        if gx_state::mutant::on("copy-run-picks-stop-at-eight") {
            run.total = run.total.min(run.start + 8);
        }
        return Ok(Some(run));
    }
    sized(cx, (o, spell, false), run).map(Some)
}

/// [`of_obj`] for an ability's stack object `o`: an activated ability's, whose frame is at
/// `Some(at)`, or a triggered ability's (`None`: no X, CR 603.3d).
pub(crate) fn of_ability<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, effect): (ObjRef, &Spell<'_>),
    at: Option<usize>,
) -> Result<Option<Run>, StepError> {
    match of_at(cx, effect.routine, at)? {
        Some(run) => sized(cx, (o, effect, true), run).map(Some),
        None => Ok(None),
    }
}

/// The count a write to the targets run of `spell` on stack object `o` names (CR 601.2c):
/// with a run word, the run's count once written, else its places and picks ([`of_obj`],
/// or [`of_ability`] for an ability, `at` its frame when it announces X), so a place
/// chosen before the picks allocates the whole run; else `n`, the places. A program with
/// no run word pays one bool test.
pub(crate) fn whole<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, spell, ability): (ObjRef, Option<&Spell<'_>>, bool),
    at: Option<usize>,
    n: u8,
) -> Result<u8, StepError> {
    let Some(spell) = spell.filter(|_| cx.env.run_words) else {
        return Ok(n);
    };
    if let Some((_, have)) =
        cx.g.regions()
            .slots
            .get(usize::from(o.slot))
            .and_then(|s| stack_word::run(s.targets_at))
    {
        return Ok(have as u8);
    }
    let run = match (ability, at) {
        (false, Some(at)) => of_obj(cx, (o, spell), at)?,
        _ => of_ability(cx, (o, spell), at)?,
    };
    Ok(run.map_or(n, |r| r.total as u8))
}

/// [`whole`] for the cast frame at `at`, whose places are its `N_TGT`.
pub(crate) fn cast_count<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, spell): (ObjRef, Option<&Spell<'_>>),
    at: usize,
) -> Result<u8, StepError> {
    let n = cx.read(at + super::N_TGT, 1) as u8;
    whole(cx, (o, spell, false), Some(at), n)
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
) -> ([u32; MAX_TARGETS], usize) {
    let mut out = [stack_word::UNCHOSEN; MAX_TARGETS];
    if super::candidates::upto::may_repeat() {
        return (out, 0);
    }
    let r = g.regions();
    let Some((first, n)) = r
        .slots
        .get(usize::from(o.slot))
        .and_then(|s| stack_word::run(s.targets_at))
    else {
        return (out, 0);
    };
    let end = i.min(n);
    let mut k = 0;
    for e in run.start..end {
        if let (Some(t), Some(d)) = (r.targets.get(first + e), out.get_mut(k)) {
            *d = t.to_u32();
            k += 1;
        }
    }
    (out, k)
}

/// The codes a candidate list gives the picks entries `start..i` of stack object `o` hold ([`super::code_of`]); the
/// rest is [`stack_word::UNCHOSEN`], which is no code.
fn taken_codes<G: EmitStore + ?Sized>(
    g: &mut G,
    o: ObjRef,
    run: &Run,
    i: usize,
) -> [u32; MAX_TARGETS] {
    let (mut t, n) = taken(g, o, run, i);
    for v in t.iter_mut().take(n) {
        *v = super::code_of(g, *v).unwrap_or(stack_word::UNCHOSEN);
    }
    t
}

/// [`list_but`] that leaves out no candidate for its cost.
pub(crate) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, run, i): (ObjRef, &Run, usize),
    (spec, by_source): (&Target, (u8, u32)),
    sink: &mut Sink,
) -> Result<(), StepError> {
    list_but(cx, (o, run, i), (spec, by_source), &None, sink)
}

/// Lists the candidates of pick `i` of `run` (CR 601.2c): the word's legal
/// targets but those an earlier pick took and those in `out`.
fn list_but<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, run, i): (ObjRef, &Run, usize),
    (spec, by_source): (&Target, (u8, u32)),
    out: &Option<Set>,
    sink: &mut Sink,
) -> Result<(), StepError> {
    // CR 601.2c, 115.1d: an "up to X" or "any number" word may stop at any pick.
    let first = i == run.start && candidates::upto::needs_one();
    if (run.open || super::count::done_early()) && !first {
        sink.push(candidates::upto::DONE);
    }
    let (t, n) = taken(cx.g, o, run, i);
    // CR 707.10c: the target the pick has, unless an earlier pick took it (115.3), and
    // its listed code while it is the same object.
    let kept = kept(cx.g, o, run, i).filter(|k| !t.iter().take(n).any(|v| v == k));
    let live = kept.and_then(|k| super::code_of(cx.g, k));
    let codes = taken_codes(cx.g, o, run, i);
    // CR 601.2c, 115.7e: what a total or a comparison of the picks leaves out.
    let (bars, idle) = total::run_bars(cx, (o, run, i), spec, by_source)?;
    if !run.must
        && bars.is_none()
        && kept.is_some()
        && must_keep(cx, (o, run, i), (spec, by_source), live)?
    {
        sink.push(candidates::upto::DONE);
        return Ok(());
    }
    let mut listed = false;
    candidates::candidates(cx, spec, o.slot, by_source, |c| {
        let has = run.must && live == Some(c);
        if !has && !codes.contains(&c) && !holds(out, c) && !holds(&bars, c) {
            listed |= live == Some(c);
            sink.push(code(class::CHOOSE, c));
        }
        true
    })?;
    // CR 707.10c, 608.2b: a kept target no longer legal, or that the total leaves out, is kept by `DONE`, never listed.
    // CR 115.7d, 115.7e: once a target was changed the final set has to keep to the total, and another answer does.
    let breaks = !idle || live.is_some_and(|c| holds(&bars, c));
    let breaks = run.must || breaks && run.changed && !done_may_break();
    if kept.is_some() && !listed && !breaks {
        sink.push(candidates::upto::DONE);
    }
    Ok(())
}

/// Whether pick `i` of new targets `run`, whose target `live` lists (`None`: not an object
/// any more), may only keep it (CR 115.3, 601.2c, 707.10c; #6491). Every pick has one spec,
/// so the later picks can all be answered while those an earlier pick displaced (it took
/// the target they hold, so they must change) are no more than the legal targets no pick
/// holds. Only a change from a target no longer legal lowers that margin, by one: such a
/// pick changes while the margin is above 0, and else is kept as it is.
fn must_keep<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, run, i): (ObjRef, &Run, usize),
    (spec, by_source): (&Target, (u8, u32)),
    live: Option<u32>,
) -> Result<bool, StepError> {
    // Engine point (CR 115.3, 707.10c): a change may take the last target a later pick
    // could move to, and that pick is then posed with no answer.
    if gx_state::mutant::on("copy-pick-strands-later") {
        return Ok(false);
    }
    let (ts, n) = super::targets_run(cx.g, o);
    let earlier = ts.get(run.start..i).unwrap_or(&[]);
    let later = ts.get(i + 1..run.total.min(n)).unwrap_or(&[]);
    let displaced = later
        .iter()
        .filter(|&&v| v != stack_word::UNCHOSEN && earlier.contains(&v))
        .count();
    let mut held = [None; MAX_TARGETS];
    for (h, &v) in held.iter_mut().zip(later) {
        *h = super::code_of(cx.g, v);
    }
    let taken = taken_codes(cx.g, o, run, i);
    let (mut legal, mut spare) = (false, 0usize);
    candidates::candidates(cx, spec, o.slot, by_source, |c| {
        legal |= live == Some(c);
        spare += usize::from(!taken.contains(&c) && live != Some(c) && !held.contains(&Some(c)));
        true
    })?;
    Ok(!legal && displaced >= spare)
}

/// The target pick `i` of `run` has, when its picks are new targets ([`Run::keep`]).
fn kept<G: EmitStore + ?Sized>(g: &mut G, o: ObjRef, run: &Run, i: usize) -> Option<u32> {
    if !run.keep {
        return None;
    }
    let first = stack_word::run(g.regions().slots.get(usize::from(o.slot))?.targets_at)?.0;
    let v = g.regions().targets.get(first + i)?.to_u32();
    (v != stack_word::UNCHOSEN).then_some(v)
}

/// Whether pick `i` of `run` is passed unasked (CR 707.10c): new targets leave an unchosen
/// entry unchosen, and a pick whose one answer keeps its target as it is.
pub(crate) fn passes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, spell): (ObjRef, &Spell<'_>),
    run: &Run,
    i: usize,
) -> Result<bool, StepError> {
    if !run.keep {
        return Ok(false);
    }
    let Some(k) = kept(cx.g, o, run, i) else {
        return Ok(true);
    };
    let spec = spell.targets.get(run.place).ok_or(StepError::OutOfRange)?;
    let by = super::controller(cx.g, o);
    let mut codes = [0u32; 2];
    let mut sink = Sink::all(&mut codes);
    list(cx, (o, run, i), (spec, (by, 0)), &mut sink)?;
    let n = sink.count();
    let one = codes[0];
    Ok(n == 1
        && (one == candidates::upto::DONE
            || super::code_of(cx.g, k).is_some_and(|c| one == code(class::CHOOSE, c))))
}

/// Whether the open run `run`, full at pick `i`, has grown and asks on (CR 601.2c, 115.1d): its
/// word allows more picks ("any number", a number read from the game, or an "up to X" word's X)
/// and a legal candidate is left. The run takes the entries it still needs, at most [`GROW`] at
/// once; a run that holds no more ([`most`]) is a counted stall rather than a word cut short (D6).
/// `ability`: `o` is an activated or triggered ability; `by_source`: who chooses, for what.
pub(crate) fn grows<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, spell, ability): (ObjRef, &Spell<'_>, bool),
    (run, i): (&Run, usize),
    by_source: (u8, u32),
) -> Result<bool, StepError> {
    if !run.open
        || run.keep
        || i < run.total
        || run.total < run.start + room(run.start)
        || run.total >= run.start.saturating_add(run.x)
    {
        return Ok(false);
    }
    grow(cx, (o, spell, ability), (run, i), by_source)
}

/// [`grows`] for a run at least as full as it is first allocated.
#[cold]
#[inline(never)]
fn grow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, spell, ability): (ObjRef, &Spell<'_>, bool),
    (run, i): (&Run, usize),
    by_source: (u8, u32),
) -> Result<bool, StepError> {
    // CR 601.2c: a run `DONE` ended is not full; the caster chose to stop.
    let (ts, _) = super::targets_run(cx.g, o);
    if ts.get(run.total - 1) == Some(&stack_word::UNCHOSEN) {
        return Ok(false);
    }
    let spec = spell.targets.get(run.place).ok_or(StepError::OutOfRange)?;
    let by = super::controller(cx.g, o);
    // A run the number read from the game, or the amount divided, ended is whole, though
    // candidates are left.
    let cap = read_cap(cx, (o, by), (spell, ability), run.place)?
        .min(divide::run_cap(spell))
        .min(run.x);
    let want = cap.saturating_sub(run.total - run.start);
    if want == 0 {
        return Ok(false);
    }
    let mut codes = [0u32; 2];
    let mut sink = Sink::all(&mut codes);
    list(cx, (o, run, i), (spec, by_source), &mut sink)?;
    // `DONE` is listed first; any code past it is a candidate the run cannot hold yet.
    let left = (sink.count() as usize).saturating_sub(1);
    if left == 0 {
        return Ok(false);
    }
    let mut end = run.start + most(run.start);
    if spell.divide != 0 {
        end = end.min(divide::MAX_SHARES);
    }
    let total = (run.total + want.min(left).min(GROW)).min(end);
    if total == run.total {
        return Err(full(run.total + 1, end));
    }
    // Engine point (CR 601.2c, 115.1d): wrong, the word ends at the first 32 entries.
    if gx_state::mutant::on("open-run-never-grows") {
        return Ok(false);
    }
    entry(cx, o, (run.total, total), stack_word::UNCHOSEN)?;
    Ok(true)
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
    // New targets were asked of the final set ([`resume`]).
    if !run.keep && !total::run_takes(cx, (o, run, i), v)? {
        return Err(StepError::OutOfRange);
    }
    // New targets rewrite a run already written: the write names its whole count.
    let total = match run.keep {
        true => super::targets_run(cx.g, o).1,
        false => run.total,
    };
    entry(cx, o, (i, total), v)
}

/// Writes `v` as entry `i` of the targets run of `o`, of `total` entries.
fn entry<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    (i, total): (usize, usize),
    v: u32,
) -> Result<(), StepError> {
    let b = cx.batch()?;
    let c = stack_word::c(stack_word::TARGETS, i as u8, total as u8);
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
    let spell = super::spell_for(cx, prog, f, o.slot)?;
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
        let out = number::refused(cx, f, (o, &spell), (&run, i))?;
        return list_but(cx, (o, &run, i), (spec, (by, 0)), &out, sink);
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
        && let Some((o, spell, run, i)) = at_pick(cx, f)
    {
        if run.must {
            return Err(StepError::OutOfRange);
        }
        if run.keep {
            return keep_by_done(cx, f, (o, &spell), (&run, i));
        }
        if run.open || super::count::done_early() {
            return cx.set(f.at as usize + CURSOR, 1, run.total as u64);
        }
    }
    if class_of(action) == class::CHOOSE
        && let Some((o, spell, run, i)) = at_pick(cx, f)
    {
        if stops(cx, f, (o, &spell), &run)? {
            return Err(StepError::OutOfRange);
        }
        let v = candidates::answered(cx, arg_of(action), o.slot)?;
        let spec = *spell.targets.get(run.place).ok_or(StepError::OutOfRange)?;
        let (by, colours) = (
            super::controller(cx.g, o),
            target::source_colours(cx, o.to_u32())?,
        );
        let legal = target::legal(cx, &spec, v, (by, o.to_u32()), colours)?
            && !(run.keep && barred(cx, (o, &run, i), (&spec, by), v)?);
        let old = kept(cx.g, o, &run, i);
        let legal = legal && !(run.must && old == Some(v));
        pick(cx, (f.at as usize, CURSOR), (o, &run, i), (v, legal))?;
        if run.keep && !run.changed && old != Some(v) {
            let at = f.at as usize + super::FLAGS;
            let fl = cx.read(at, 1) | u64::from(flag::TARGET_CHANGED);
            cx.set(at, 1, fl)?;
        }
        return Ok(());
    }
    super::resume(cx, f, d, action)
}

/// Whether the word's total or comparison leaves `v` out of pick `i` ([`total::run_bars`]).
fn barred<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (ObjRef, &Run, usize),
    (spec, by): (&Target, u8),
    v: u32,
) -> Result<bool, StepError> {
    let (bars, _) = total::run_bars(cx, at, spec, (by, 0))?;
    Ok(super::code_of(cx.g, v).is_some_and(|c| holds(&bars, c)))
}

/// Whether pick `i` may add nothing to the word's total, its target no longer legal ([`total::run_bars`]).
fn idles<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (ObjRef, &Run, usize),
    spec: &Target,
) -> Result<bool, StepError> {
    let by = super::controller(cx.g, at.0);
    Ok(!at.1.changed || done_may_break() || total::run_bars(cx, at, spec, (by, 0))?.1)
}

/// Engine point (CR 115.7d): wrong, a target is kept though another one changed and the set then breaks the total.
fn done_may_break() -> bool {
    gx_state::mutant::on("done-breaks-the-new-total")
}

/// CR 707.10c, 608.2b: `DONE` keeps pick `i`'s target as it is, when it is no longer a
/// legal target or the picks' total leaves it out (else it is listed, and chosen as any other) and no earlier pick took it
/// or, for that total, changed (CR 115.7d, 115.7e).
fn keep_by_done<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, spell): (ObjRef, &Spell<'_>),
    (run, i): (&Run, usize),
) -> Result<(), StepError> {
    let k = kept(cx.g, o, run, i).ok_or(StepError::OutOfRange)?;
    if repeats(cx, (o, run, i), k) {
        return Err(StepError::OutOfRange);
    }
    let spec = *spell.targets.get(run.place).ok_or(StepError::OutOfRange)?;
    let mut legal = false;
    if super::code_of(cx.g, k).is_some() {
        let (by, colours) = (
            super::controller(cx.g, o),
            target::source_colours(cx, o.to_u32())?,
        );
        legal = target::legal(cx, &spec, k, (by, o.to_u32()), colours)?;
        if legal && (run.changed && !done_may_break() || !barred(cx, (o, run, i), (&spec, by), k)?)
        {
            return Err(StepError::OutOfRange);
        }
    }
    if !legal && !idles(cx, (o, run, i), &spec)? {
        return Err(StepError::OutOfRange);
    }
    cx.set(f.at as usize + CURSOR, 1, i as u64 + 1)
}

/// Whether pick `i` of the run word of `spell` on stack object `o` can become another legal target, judged for `by` (CR
/// 115.7a); `None` when entry `i` is no pick of a run.
pub(super) fn another<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, spell): (ObjRef, &Spell<'_>),
    i: usize,
    by: u8,
) -> Result<Option<bool>, StepError> {
    let Some(run) = of_at(cx, spell.routine, None)?.filter(|r| i >= r.start) else {
        return Ok(None);
    };
    // Engine point (CR 115.7a): wrong, a pick of a run stays the target it is.
    if gx_state::mutant::on("run-pick-never-changed") {
        return Ok(Some(false));
    }
    let mut run = chosen(cx.g, o, run);
    run.must = true;
    let spec = spell.targets.get(run.place).ok_or(StepError::OutOfRange)?;
    let mut codes = [0u32; 1];
    let mut sink = Sink::all(&mut codes);
    list(cx, (o, &run, i), (spec, (by, 0)), &mut sink)?;
    Ok(Some(sink.count() > 0))
}

/// The spec of entry `i` of `spell`'s targets run when it is a pick of the run word (CR 601.2c).
pub(in crate::control) fn pick_spec(
    prog: &dyn Program,
    spell: &Spell<'_>,
    i: usize,
) -> Option<Target> {
    let start = usize::from(prog.run_word(spell.routine)).checked_sub(1)?;
    let word = spell.targets.get(word_place(prog, spell)?).copied();
    word.filter(|_| i >= start)
}

/// The own place of `spell`'s run word, which holds no target: its picks do (CR 601.2c).
pub(super) fn word_place(prog: &dyn Program, spell: &Spell<'_>) -> Option<usize> {
    let start = usize::from(prog.run_word(spell.routine)).checked_sub(1)?;
    place_of(prog, spell.routine, start)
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
    let place = place_of(prog, spell.routine, start).ok_or(StepError::OutOfRange)?;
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
    let (ts, _) = super::targets_run(cx.g, o);
    if live > 0 && !total::run_keeps(cx, (o, place), ts.get(start..n).unwrap_or(&[]))? {
        for e in start..n {
            entry(cx, o, (e, n), stack_word::UNCHOSEN)?;
        }
        live = 0;
    }
    Ok((live, chosen))
}
