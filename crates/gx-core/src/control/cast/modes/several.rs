//! `gx-core::control::cast::modes::several`: the mode stage of a spell that
//! chooses more than one mode, or a number of them (CR 700.2, 700.2a,
//! 700.2d, 601.2b; `Program::mode_pick` other than `ModePick::ONE`).
//!
//! The stage asks again for each mode: every mode not yet chosen whose
//! targets can be chosen (601.2c; a mode is chosen at most once, 700.2d),
//! and `DONE` once `min` modes are chosen. A mode that may be chosen again
//! is written as copies next to each other (`Program::mode_same`): copy `j`
//! is offered once copy `j - 1` is chosen, so equal answers list once. With
//! a budget (107.18, 700.2i) a mode that takes the weights past it is not
//! offered, and a mode with its own cost (700.2h) is offered only if the
//! total can still be paid. It ends at `max`, or at `DONE`.
//! The chosen bits gather in the frame's `modes` word and, after each
//! choice, in the stack object's mode word (the choice run's word 0), so
//! the target stage then walks every chosen mode's targets ([`super::pick`]).
//! A "choose one" spell comes here only if its modes have costs: else its stage is `announce`'s.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md) "Modes and their targets".

use gx_prog::spell::{ModePick, ModeWhen, Spell};
use gx_state::event::{Event, EventKind as K, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::Program;

use super::super::super::{Ctx, FrameRef, GameStore, StepError};
use super::super::costmods::taxed::whole::announced;
use super::super::kick::Pay;
use super::super::{CURSOR, MAX_MODES, MODES, PART, SEAT, stage};
use super::pick::{Picked, Ranges};
use crate::legal::{Sink, arg_of, class, class_of, code};

/// The spell's pick when it is not "choose one": `None` sends the mode
/// stage down its one-mode path (one compare per mode decision). One mode of several that each have
/// a cost of their own (CR 700.2h) takes this path too, which lists only a mode the seat can pay.
pub(crate) fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    prog: &dyn Program,
    spell: &Spell<'_>,
    (o, seat): (ObjRef, u8),
) -> Result<Option<ModePick>, StepError> {
    let pick = pick_now(cx, spell.routine, (seat, o.to_u32()))?;
    // CR 700.2e: a spell another player chooses the modes of takes this path too.
    let several = pick != ModePick::ONE
        || super::chooser::another(prog, spell)
        || (cx.env.has_mode_costs && !prog.mode_costs(spell.routine).is_empty());
    Ok(several.then_some(pick))
}

/// How many modes the modal spell or trigger `routine` of `seat` chooses (CR 700.2,
/// 700.2d): its pick, or the one its condition brings, asked as the modes are chosen
/// (CR 601.2b, 603.3c) with `source` as the object that has the ability.
pub(in crate::control) fn pick_now<J, L, G, C>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    routine: u16,
    (seat, source): (u8, u32),
) -> Result<ModePick, StepError>
where
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
{
    let prog = cx.env.derive.prog;
    match prog.mode_when(routine) {
        Some(w) => by_condition(cx, w, (seat, source)),
        None => Ok(prog.mode_pick(routine)),
    }
}

/// [`pick_now`] of a count with a condition, out of line.
#[cold]
#[inline(never)]
fn by_condition<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    w: &ModeWhen,
    (seat, source): (u8, u32),
) -> Result<ModePick, StepError> {
    cx.pull(gx_view::derive::ViewId::Chars)?;
    let prog = cx.env.derive.prog;
    // Engine point (wrong, CR 700.2, 903.3): the condition always holds.
    let holds = gx_state::mutant::on("commander-modes-ignore-commander")
        || crate::trigger::cond::holds(cx.g, &*cx.d, prog, &w.cond, seat, source, None);
    Ok(if holds { w.then } else { w.otherwise })
}

/// The pick of the modal spell `routine` when it is `kicked` or when it is not, if that decides it
/// ("choose one. If this spell was kicked, choose both instead"; CR 601.2b, 700.2).
pub(in crate::control::cast) fn by_kick(
    prog: &dyn Program,
    routine: u16,
    kicked: bool,
) -> Option<ModePick> {
    let w = prog.mode_when(routine)?;
    if w.cond.kind != gx_prog::spell::cond::KICKED {
        return None;
    }
    let holds = kicked != (w.cond.cmp != 0);
    Some(if holds { w.then } else { w.otherwise })
}

/// The modal `spell` as it is cast kicked with no mode chosen, so without a target, if it then chooses "any
/// number" of its modes: none is a number (CR 107.1c, 601.2b, 700.2a).
pub(in crate::control::cast) fn modeless_kicked<'a>(
    prog: &dyn Program,
    spell: &Spell<'a>,
) -> Option<Spell<'a>> {
    // Engine point (wrong, CR 107.1c): with no mode that can be chosen the kicked cast is not listed.
    let none = spell.modes != 0
        && by_kick(prog, spell.routine, true).is_some_and(|p| p.least() == 0)
        && !gx_state::mutant::on("kicked-without-a-mode-unlisted");
    none.then_some(Spell {
        modes: 0,
        targets: &[],
        ..*spell
    })
}

/// Whether a cast that is `kicked`, or is not, asks for more modes than have their targets, so that this may not
/// be announced (CR 601.2, 601.2e, 700.2a). "Any number" asks for none.
pub(in crate::control::cast) fn kick_dead_end<J, L, G, C>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    (o, seat): (ObjRef, u8),
    kicked: bool,
) -> Result<bool, StepError>
where
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
{
    let prog = cx.env.derive.prog;
    let Some(pick) = by_kick(prog, spell.routine, kicked) else {
        return Ok(false);
    };
    let mut need = pick.least();
    for m in 0..count(spell) {
        if need == 0 {
            break;
        }
        need -= u8::from(super::feasible_mode(
            cx, prog, spell, o.slot, seat, m, None,
        )?);
    }
    Ok(need != 0)
}

/// "If you controlled a Mount as you cast this spell" (`Program::mode_when` of a spell without
/// modes): asked as the spell becomes cast (CR 601.2i), its costs paid, and kept in the spell's
/// mode word ([`stack_word::AS_CAST`]). A copy was not cast, so for it the answer is no (CR 707.10).
#[inline]
pub(in crate::control::cast) fn as_cast<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    (o, seat): (ObjRef, u8),
) -> Result<(), StepError> {
    match cx.env.derive.prog.mode_when(spell.routine) {
        Some(w) if spell.modes == 0 => keep(cx, w, (o, seat)),
        _ => Ok(()),
    }
}

/// [`as_cast`] of a spell that asks.
#[cold]
#[inline(never)]
fn keep<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    w: &ModeWhen,
    (o, seat): (ObjRef, u8),
) -> Result<(), StepError> {
    cx.pull(gx_view::derive::ViewId::Chars)?;
    let prog = cx.env.derive.prog;
    let holds = crate::trigger::cond::holds(cx.g, &*cx.d, prog, &w.cond, seat, o.to_u32(), None);
    let answer = if holds {
        stack_word::HELD
    } else {
        stack_word::NOT_HELD
    };
    let b = cx.batch()?;
    let row = Event::new(K::StackWord, b)
        .with_a(o.to_u32())
        .with_b(answer | stack_word::AS_CAST)
        .with_c(stack_word::c(stack_word::CHOICES, 0, 1));
    cx.emit_with(&row, &[])?;
    Ok(())
}

/// The modes `spell` may name: its count, at most a mode word's.
fn count(spell: &Spell<'_>) -> u32 {
    u32::from(spell.modes).min(MAX_MODES)
}

/// Whether unchosen mode `v` can be added to `chosen` (CR 601.2b, 601.2c,
/// 601.2d): its own targets are feasible and, when `spell.divide > 0`, the
/// cumulative chosen targets stay `<= spell.divide` with a valid completion
/// to at least `pick.min` modes within `spell.divide`.
fn can_choose<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (spell, o, seat): (&Spell<'_>, ObjRef, u8),
    pick: ModePick,
    (chosen, v): (u32, u32),
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let slot = o.slot;
    if !super::offered(cx, f, (prog, spell, o, seat), (chosen, v, pick.least()))? {
        return Ok(false);
    }
    // Engine point (CR 107.18): wrong, a repeated copy of a mode is never offered.
    let repeat = |c: u32| c & 1 << (v - 1) == 0 || gx_state::mutant::on("repeated-mode-runs-once");
    if v > 0 && prog.mode_same(spell.routine) & 1 << v != 0 && repeat(chosen) {
        return Ok(false);
    }
    if pick.budget > 0 && weight(prog, spell.routine, chosen | 1 << v) > u32::from(pick.budget) {
        return Ok(false);
    }
    if !affordable(cx, f, (spell, o, seat), pick, chosen | 1 << v)? {
        return Ok(false);
    }
    if spell.divide == 0 {
        return Ok(true);
    }
    let div = usize::from(spell.divide);
    let offsets = prog.mode_targets(spell.routine);
    let n_tgt = spell.targets.len().min(8);
    let word = chosen | 1 << v;
    let used = Picked::of(Ranges::new(offsets, n_tgt, word)).len();
    if used > div {
        return Ok(false);
    }
    let need = usize::from(pick.least()).saturating_sub(word.count_ones() as usize);
    if need == 0 {
        return Ok(true);
    }
    let mut buckets = [0u8; 9];
    for m in (0..count(spell)).filter(|m| word & 1 << m == 0) {
        if super::feasible_mode(cx, prog, spell, slot, seat, m, None)? {
            let t = super::target_range(offsets, n_tgt, m).len();
            if let Some(b) = buckets.get_mut(t) {
                *b = b.saturating_add(1);
            }
        }
    }
    Ok(super::fits_divide(&buckets, need, div - used))
}

/// The weights of the modes of `word` (CR 107.18, 700.2i): 1 each unless
/// `Program::mode_weights` names the mode.
fn weight(prog: &dyn Program, routine: u16, word: u32) -> u32 {
    let w = prog.mode_weights(routine);
    (0..32)
        .filter(|m| word & 1 << m != 0)
        .map(|m| w.get(m as usize).map_or(1, |&x| u32::from(x)))
        .sum()
}

/// Whether the seat can pay for `word`'s modes (CR 601.2b, 601.2f, 702.120a):
/// each mode past the first adds the pick's surcharge to the total and each
/// mode its own cost (700.2h), so a mode the seat could not then pay for is
/// not offered. Without own costs the modes the pick requires (`min`) are
/// always offered, since the cast needs them anyway; the window's abandon
/// covers a cast nothing can pay for (CR 601.2h).
fn affordable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (spell, o, seat): (&Spell<'_>, ObjRef, u8),
    pick: ModePick,
    word: u32,
) -> Result<bool, StepError> {
    let n = word.count_ones();
    let costs = !cx.env.derive.prog.mode_costs(spell.routine).is_empty();
    if !costs && (pick.surcharge == [0; 8] || n <= u32::from(pick.least())) {
        return Ok(true);
    }
    let extra = super::extra_of(cx.env.derive.prog, spell.routine, pick, word);
    if extra == [0; 8] {
        return Ok(true);
    }
    let Some(pay) = Pay::build(cx, f, seat, spell, (o, false))? else {
        return Ok(true);
    };
    // The wrong engine (scoped point `ModeCostAskedByOneWalk`) looks once.
    if gx_state::mutant::on("mode-cost-asked-by-one-walk") {
        return Ok(pay.pays_extra(extra));
    }
    pay.pays_total(cx, seat, extra)
}

/// Lists the next mode choice (CR 601.2b, 700.2d): each mode not yet
/// chosen whose targets can be chosen, ascending, then `DONE` once `min`
/// are chosen.
pub(crate) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (spell, o, seat): (&Spell<'_>, ObjRef, u8),
    pick: ModePick,
    sink: &mut Sink,
) -> Result<(), StepError> {
    // 700.2e: the controller first picks which other player chooses.
    if super::chooser::list(cx, f, (spell, seat), sink) {
        return Ok(());
    }
    let chosen = cx.read(f.at as usize + MODES, 4) as u32;
    let done = chosen.count_ones() >= u32::from(pick.least());
    let rest = |v: &u32| chosen & 1 << v == 0;
    // CR 601.2f, 601.2h: only a mode whose targets can be paid for.
    let mut paid = None;
    if announced::asks(cx, f, (o, spell)) {
        let mut can = 0u32;
        for v in (0..count(spell)).filter(rest) {
            can |= u32::from(can_choose(cx, f, (spell, o, seat), pick, (chosen, v))?) << v;
        }
        paid = Some(announced::modes(cx, f, (o, spell), (chosen, can), done)?);
    }
    for v in (0..count(spell)).filter(rest) {
        // 601.2b, 601.2c, 601.2d: only a mode whose targets can be chosen and fit divide.
        let can = match paid {
            Some(can) => can & 1 << v != 0,
            None => can_choose(cx, f, (spell, o, seat), pick, (chosen, v))?,
        };
        if !can {
            continue;
        }
        if !sink.push(code(class::CHOOSE, v)) {
            return Ok(());
        }
    }
    if done {
        sink.push(code(class::DONE, 0));
    }
    Ok(())
}

/// Answers mode `v` (CR 601.2b, 700.2d): a listed mode is added to the
/// frame's word; at `max` modes the stage ends. The new mode word, for the
/// caller's `StackWord`.
pub(crate) fn choose<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (spell, o, seat): (&Spell<'_>, ObjRef, u8),
    pick: ModePick,
    v: u32,
) -> Result<u32, StepError> {
    let at = f.at as usize;
    let chosen = cx.read(at + MODES, 4) as u32;
    if v >= count(spell)
        || chosen & 1 << v != 0
        || !can_choose(cx, f, (spell, o, seat), pick, (chosen, v))?
    {
        return Err(StepError::OutOfRange);
    }
    let word = chosen | 1 << v;
    cx.set(at + MODES, 4, u64::from(word))?;
    let n = word.count_ones();
    if n >= u32::from(pick.max) || n >= count(spell) {
        end(cx, f, spell, word)?;
    } else if cx.read(at + PART, 1) == 0 {
        // Kickers are announced (part 1): the stage asks only modes now.
        cx.set(at + PART, 1, 1)?;
    }
    Ok(word)
}

/// Answers `DONE` (CR 601.2b): with at least `min` modes chosen, the stage
/// ends. Any other code, or `DONE` before `min`, is out of range.
pub(crate) fn done<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    spell: &Spell<'_>,
    pick: ModePick,
    action: u32,
) -> Result<(), StepError> {
    let at = f.at as usize;
    if f.pc != stage::ANNOUNCE || cx.read(at + PART, 1) >= 2 {
        return Err(StepError::OutOfRange);
    }
    let word = cx.read(at + MODES, 4) as u32;
    if class_of(action) != class::DONE
        || arg_of(action) != 0
        || word.count_ones() < u32::from(pick.least())
    {
        return Err(StepError::OutOfRange);
    }
    end(cx, f, spell, word)
}

/// The mode stage is over (part 2): the target stage starts at the first
/// target of the chosen modes (CR 601.2c).
fn end<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    spell: &Spell<'_>,
    word: u32,
) -> Result<(), StepError> {
    let at = f.at as usize;
    let prog = cx.env.derive.prog;
    // CR 700.17: the chooser faces a dilemma.
    let seat = cx.read(at + SEAT, 1) as u8;
    let chooser = super::chooser::seat_of(cx, f, (prog, spell), seat);
    crate::trigger::dilemma::record(cx, chooser)?;
    let offsets = prog.mode_targets(spell.routine);
    let first = Picked::of(Ranges::new(offsets, spell.targets.len().min(8), word)).start();
    cx.set(at + PART, 1, 2)?;
    cx.set(at + CURSOR, 1, first as u64)
}
