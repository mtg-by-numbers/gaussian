//! `gx-core::control::resolve::splice`: a spliced spell's resolution (CR
//! 702.47c, 702.47d, 608.2b, 612.10). Design:
//! [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Splice".
//!
//! The spell's `spliced` fact says `k` cards are spliced on; mark `SPLICE_i`
//! holds card `i`'s id in the order chosen; their target specs follow the main
//! spell's in its one targets run. [`recheck`] tests every part's targets at
//! first entry (the main part's dead bits stay in `dead`, the rest wait in
//! `half_dead`, as a fused spell's right half's do); [`next`] then turns the
//! frame to each part in mark order, clearing its mark as it starts, so a
//! suspension resumes in the part the header `routine` names ([`running`]).
//! Every part runs as the spell (CR 702.47c).

use gx_prog::spell::Spell;
use gx_state::event::{EmitStore, Event, EventKind as K, stack_word};
use gx_state::facts;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::Program;

use super::super::{Ctx, Flow, FrameRef, GameStore, StepError, cast};
use super::{AUX, DEAD, FLAGS, HALF_DEAD, ITER, flag, reg_at};
use crate::marks::{link, used_rows};

/// How many `SPLICE_i` ids there are.
const MARKS: usize = (link::SPLICE.1 - link::SPLICE.0 + 1) as usize;

/// How many cards are spliced onto stack object `o` (CR 702.47b): the
/// `spliced` fact less its "asked" step; 0 when it has none.
pub(crate) fn count<G: EmitStore + ?Sized>(g: &mut G, o: ObjRef) -> usize {
    let r = g.regions();
    let w = gx_state::store::resolve(r.slots, o)
        .and_then(|si| r.facts.get(usize::from(si)))
        .map_or(0, |&w| facts::get(w, facts::SPLICED));
    (w as usize).saturating_sub(1)
}

/// The live `SPLICE_i` row of `o`: its row and the spliced card's id.
pub(crate) fn mark<G: EmitStore + ?Sized>(g: &mut G, o: ObjRef, i: usize) -> Option<(usize, u16)> {
    let id = link::SPLICE.0 + i as u16;
    let r = g.regions();
    used_rows(r.links_free, r.links.len()).find_map(|j| {
        let rec = r.links.get(j)?;
        (rec.owner == o.to_u32() && rec.link == id).then_some((j, rec.value))
    })
}

/// The spell routine of spliced card `i` of `o`.
fn part<'p, G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &'p dyn Program,
    o: ObjRef,
    i: usize,
) -> Option<Spell<'p>> {
    let (_, card) = mark(g, o, i)?;
    prog.spell(card, 0)
}

/// The lowest part of `o` still marked: its index, its mark's row and its spell.
pub(super) fn first<'p, G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &'p dyn Program,
    o: ObjRef,
) -> Option<(usize, usize, Spell<'p>)> {
    (0..MARKS).find_map(|i| Some((i, mark(g, o, i)?.0, part(g, prog, o, i)?)))
}

/// How many targets the parts of `o` still marked have: the end of its run.
pub(super) fn owed<G: EmitStore + ?Sized>(g: &mut G, prog: &dyn Program, o: ObjRef) -> usize {
    let parts = (0..MARKS).filter_map(|i| part(g, prog, o, i));
    parts.map(|p| p.targets.len()).sum()
}

/// `regs` of the frame `o` resolves with: the main spell's, its set count
/// (high nibble) raised to the largest among the spliced parts, so the frame's
/// set tail serves every part (CR 702.47c).
pub(crate) fn regs<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    o: ObjRef,
    main: u8,
) -> u8 {
    let parts = (0..count(g, o)).filter_map(|i| part(g, prog, o, i));
    parts.map(|p| p.regs >> 4).fold(main >> 4, u8::max) << 4 | main & 0xF
}

/// The target count of `o`'s own text when splice text follows it (CR 707.2: a
/// copy has none of the spliced text's targets); `None` when nothing is spliced.
pub(crate) fn main_targets<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    o: ObjRef,
) -> Option<usize> {
    if count(g, o) == 0 {
        return None;
    }
    let r = g.regions();
    let s = gx_state::store::resolve(r.slots, o).and_then(|si| r.slots.get(usize::from(si)))?;
    super::effect_of(prog, s).map(|sp| sp.targets.len().min(8))
}

/// First entry (CR 702.47d, 608.2b): every part's targets rechecked, their
/// dead bits into `half_dead`. Returns whether there are parts, and their target, live and chosen counts.
pub(super) fn recheck<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    main: usize,
    (by, colours): ((u8, u32), u8),
) -> Result<(bool, usize, usize, usize), StepError> {
    let (prog, k) = (cx.env.derive.prog, count(cx.g, o));
    let t = cast::targets_of(cx.g, o, 8);
    let (mut at, mut live, mut chosen, mut half) = (main, 0, 0, 0u16);
    for i in 0..k {
        let Some(sp) = part(cx.g, prog, o, i) else {
            continue;
        };
        for spec in sp.targets {
            let Some(&v) = t.get(at) else { break };
            let ok = crate::target::legal_from(cx, spec, v, by, colours, o.to_u32())?;
            live += usize::from(ok);
            chosen += usize::from(v != crate::exec::UNCHOSEN);
            half |= u16::from(!ok) << (at - main);
            at += 1;
        }
    }
    if half != 0 {
        cx.set(f.at as usize + HALF_DEAD, 1, u64::from(half))?;
    }
    Ok((k > 0, at - main, live, chosen))
}

/// The text a `Resolve` frame runs: the spliced part its header `routine`
/// names while one runs (CR 702.47b), else the fused half or `spell`.
#[inline]
pub(super) fn half<'p>(
    prog: &'p dyn Program,
    (fused, fl, routine): (Option<u16>, u8, u16),
    spell: Spell<'p>,
) -> Spell<'p> {
    let part = (fl & flag::SPLICED_PART != 0).then(|| prog.spell_by_routine(routine));
    part.flatten()
        .unwrap_or_else(|| fused.map_or(spell, |card| super::fused::half(prog, card, fl, spell)))
}

/// The routine id the executor attributes the running text's ops to, when the stack object does not
/// tell it: a part of the text, or the text left of a spell that is `gone` from the stack (CR 608.2;
/// its caster left the game, CR 800.4a).
#[inline]
pub(super) fn routine(
    prog: &dyn Program,
    (fused, fl, routine): (Option<u16>, u8, u16),
    spell: Spell<'_>,
    gone: bool,
) -> Option<u16> {
    (fl & flag::SPLICED_PART != 0)
        .then_some(routine)
        .or_else(|| fused.map(|card| super::fused::routine(prog, card, fl, spell)))
        .or_else(|| gone.then_some(spell.routine))
}

/// The main text has ended: the next part runs, else the spell leaves the stack.
pub(super) fn end<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    (n, main): (usize, usize),
) -> Result<Flow, StepError> {
    match next(cx, f, o, main)? {
        Some(flow) => Ok(flow),
        None => super::finish::finish(cx, f, o, n, false),
    }
}

/// The frame turns to the lowest part still marked (CR 702.47b, 612.10), or
/// `None` when none is left. `main` is the main text's target count.
#[cold]
#[inline(never)]
pub(super) fn next<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    main: usize,
) -> Result<Option<Flow>, StepError> {
    let prog = cx.env.derive.prog;
    let r = cx.g.regions();
    let Some(si) = gx_state::store::resolve(r.slots, o) else {
        // The spell is gone from the stack: its later text runs all the same.
        return super::later::next(cx, f, o);
    };
    let spliced = r
        .facts
        .get(usize::from(si))
        .map_or(0, |&w| facts::get(w, facts::SPLICED));
    if spliced <= 1 {
        return Ok(None);
    }
    let Some((_, row, sp)) = first(cx.g, prog, o) else {
        return Ok(None);
    };
    // The run holds the main text's targets, then each part's: this part's
    // start is what the parts still marked leave of its end.
    let r = cx.g.regions();
    let run = r
        .slots
        .get(usize::from(o.slot))
        .and_then(|s| stack_word::run(s.targets_at));
    let run = run.map_or(0, |(_, n)| n);
    let off = run.saturating_sub(owed(cx.g, prog, o)).max(main);
    let n = sp.targets.len().min(8);
    let t = cast::targets_of(cx.g, o, 8);
    let half = cx.read(f.at as usize + HALF_DEAD, 1) as u8;
    let dead = (half >> (off - main)) & ((1u16 << n) - 1) as u8;
    let mut regs = [0u32; 8];
    for (r, v) in regs.iter_mut().enumerate() {
        let live = t.get(off + r).filter(|_| r < n && dead >> r & 1 == 0);
        *v = live.copied().unwrap_or(0);
    }
    super::later::forget(cx, o)?;
    let flow = begin(cx, f, (regs, dead), (sp.routine, row))?;
    // CR 608.2m: a part that moves the spell leaves the parts after it to do.
    if super::later::moves_itself(sp.ops) {
        super::later::keep(cx, f, o)?;
    }
    Ok(Some(flow))
}

/// The frame starts a later part of the text: its registers and dead mask, its
/// `routine` in the header; `pc`, `iter`, `aux` and the set registers restart,
/// and the link row `row` that held the part is freed.
pub(super) fn begin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (regs, dead): ([u32; 8], u8),
    (routine, row): (u16, usize),
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    for (r, v) in regs.into_iter().enumerate() {
        if cx.read(at + reg_at(r), 4) as u32 != v {
            cx.set(at + reg_at(r), 4, u64::from(v))?;
        }
    }
    let fl = cx.read(at + FLAGS, 1) as u8;
    cx.set(at + FLAGS, 1, u64::from(fl | flag::SPLICED_PART))?;
    cx.set(
        at + core::mem::offset_of!(gx_state::store::d04_control_stack::FrameResolve, routine),
        2,
        u64::from(routine),
    )?;
    for (off, w, v) in [(DEAD, 1, u64::from(dead)), (ITER, 2, 0), (AUX, 4, 0)] {
        if cx.read(at + off, w) != v {
            cx.set(at + off, w, v)?;
        }
    }
    if f.pc != 0 {
        cx.set_pc(f.at, 0)?;
    }
    super::fused::empty_sets(cx, f)?;
    let b = cx.batch()?;
    cx.emit_with(&Event::new(K::LinkClear, b).with_c(row as u32), &[])?;
    Ok(Flow::Continue)
}
