//! `gx-core::control::cast::modes`: a modal spell's modes and their own
//! targets (CR 700.2, 700.2a, 700.2c, 700.2d, 601.2b, 601.2c, 608.2b).
//!
//! A modal spell's targets are one list, its modes' in order
//! (`Program::mode_targets` gives the first index of each mode, then one
//! past the last). Only the chosen modes' targets are chosen (601.2c) and
//! only they decide whether the spell resolves (608.2b), so every site that
//! walks a spell's targets walks [`range`] instead: the union of the chosen
//! modes' ranges ([`pick`]). A mode is listed at 601.2b only when its
//! targets can be chosen, so a listed cast reaches stage 8 (the header of
//! `cast.rs`). How many modes are chosen is `Program::mode_pick`.
//!
//! Cost: a spell with no modes reads `Spell::modes` once and gets the whole
//! list; a modal one reads its offsets and the mode word.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md) "Modes and their targets".

use core::ops::Range;

use gx_prog::spell::Spell;
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::Program;

use super::super::{Ctx, Flow, FrameRef, GameStore, StepError};
use super::candidates::{first_candidate, upto};
use super::{CURSOR, ask, controller, mode_of, stage, targets_of};
use crate::target;

mod at_x;
pub(crate) mod chooser;
pub(crate) mod pick;
pub(in crate::control) mod several;
pub(super) use at_x::{hold_at, offered};
pub(crate) use pick::Picked;

/// The target indices of mode `mode` among `n` targets (CR 700.2c): all of
/// them when `offsets` is empty (the spell is not modal), else from the
/// mode's first offset to the next; a mode the offsets do not name has none.
pub(crate) fn target_range(offsets: &[u8], n: usize, mode: u32) -> Range<usize> {
    if offsets.is_empty() {
        return 0..n;
    }
    let m = mode as usize;
    match (offsets.get(m), offsets.get(m.saturating_add(1))) {
        (Some(&a), Some(&b)) => usize::from(a).min(n)..usize::from(b).min(n),
        _ => 0..0,
    }
}

/// The target indices of stack object `o`'s chosen modes (CR 601.2b: the
/// set bits of its mode word), all of a spell's that is not modal.
#[inline]
pub(crate) fn range<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    spell: &Spell<'_>,
    o: ObjRef,
) -> Picked {
    range_with(g, prog, spell, o, prog.has_casting())
}

/// Whether the run word of modal `spell` on stack object `o` is the word of a mode that
/// was not chosen (CR 700.2c, 601.2b: the modes are chosen before X and the targets).
pub(in crate::control) fn word_unchosen<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    spell: &Spell<'_>,
) -> bool {
    let prog = cx.env.derive.prog;
    let Some(start) = usize::from(prog.run_word(spell.routine)).checked_sub(1) else {
        return false;
    };
    // Engine point (CR 700.2c): the word's picks are asked whatever modes were chosen.
    if gx_state::mutant::on("run-word-of-unchosen-mode-picked") {
        return false;
    }
    let chosen = range_with(cx.g, prog, spell, o, cx.env.has_casting);
    super::run::place_of(prog, spell.routine, start).is_some_and(|p| !chosen.has(p))
}

/// [`range`] with explicit `check_alt` (cached `cx.env.has_casting`, or false
/// for abilities and triggers).
#[inline(always)]
pub(crate) fn range_with<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    spell: &Spell<'_>,
    o: ObjRef,
    check_alt: bool,
) -> Picked {
    let p = if spell.modes == 0 {
        Picked::all(spell.targets.len())
    } else {
        modal_range(g, prog, spell, o)
    };
    let p = super::gift::restrict(g, spell, o, p);
    let p = super::announce::restrict_kicked(g, spell, o, p);
    if check_alt && p.len() != 0 {
        p.without(super::origin::inactive_alt_mask(g, prog, o))
    } else {
        p
    }
}

/// [`range`] at stage 3 (CR 601.2d): only the targets chosen. An "up to"
/// target left unchosen (`UNCHOSEN`, CR 601.2c) is given no share. Nor is a target of
/// another word ([`upto::divided_end`]).
#[inline]
pub(crate) fn divided<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    spell: &Spell<'_>,
    o: ObjRef,
    check_alt: bool,
) -> Picked {
    let p = range_with(g, prog, spell, o, check_alt);
    let t = super::targets_of(g, o, spell.targets.len().min(8));
    let gone = t.iter().enumerate().fold(0u8, |m, (i, &w)| {
        m | u8::from(w == gx_state::event::stack_word::UNCHOSEN) << i
    });
    // Engine point (CR 601.2d): wrong, a target of another word takes a share.
    if gx_state::mutant::on("other-word-takes-a-share") {
        return p.without(gone);
    }
    if spell.modes != 0 {
        let shared = spell.ops.iter().fold(0u8, |m, op| {
            if let Ok(ins) = gx_prog::op::Instr::decode(*op)
                && ins.op == gx_prog::op::Opcode::TargetShare
                && let gx_prog::op::Arg::Imm(j) = ins.args[1]
                && j < 8
            {
                m | 1 << j
            } else {
                m
            }
        });
        return p.without(gone | !shared);
    }
    let end = upto::divided_end(prog.up_to_targets(spell.routine));
    p.without(gone | (0xff00u16 >> (8 - end)) as u8)
}

/// [`range`] of a modal spell, kept out of line so a spell that is not
/// modal pays one test.
#[inline(never)]
fn modal_range<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    spell: &Spell<'_>,
    o: ObjRef,
) -> Picked {
    if gx_state::mutant::on("modal-range-takes-every-target") {
        return Picked::all(spell.targets.len());
    }
    Picked::of(pick::Ranges::new(
        prog.mode_targets(spell.routine),
        spell.targets.len().min(8),
        mode_of(g, o),
    ))
}

/// How many targets stack object `o` has: its chosen modes' (CR 608.2b).
#[inline]
pub(crate) fn count<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    spell: &Spell<'_>,
    o: ObjRef,
    check_alt: bool,
) -> usize {
    range_with(g, prog, spell, o, check_alt).len()
}

/// The first target index of mode `mode` of `spell` (where the cursor of
/// the target stage starts, CR 601.2c); 0 for a spell that is not modal.
pub(super) fn start(prog: &dyn Program, spell: &Spell<'_>, mode: u32) -> usize {
    if spell.modes == 0 {
        return 0;
    }
    target_range(
        prog.mode_targets(spell.routine),
        spell.targets.len().min(8),
        mode,
    )
    .start
}

/// Bitmask of all modes of `spell` (CR 702.42a entwine).
pub(super) fn all_modes(spell: &Spell<'_>) -> u32 {
    let n = u32::from(spell.modes).min(super::MAX_MODES);
    if n >= 32 { u32::MAX } else { (1u32 << n) - 1 }
}

/// The first target index among the modes in `word` (CR 601.2c).
pub(super) fn first_target(prog: &dyn Program, spell: &Spell<'_>, word: u32) -> usize {
    Picked::of(pick::Ranges::new(
        prog.mode_targets(spell.routine),
        spell.targets.len().min(8),
        word,
    ))
    .start()
}

/// Whether every mode of `spell` can have its targets chosen simultaneously
/// (CR 702.42a, 601.2b, 601.2c, 601.2d): used before offering entwine.
#[inline(never)]
pub(super) fn all_feasible<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    prog: &dyn Program,
    spell: &Spell<'_>,
    slot: u16,
    seat: u8,
) -> Result<bool, StepError> {
    let n = u32::from(spell.modes).min(super::MAX_MODES);
    if n < 2 {
        return Ok(false);
    }
    let offsets = prog.mode_targets(spell.routine);
    let up_to = prog.up_to_targets(spell.routine);
    let n_tgt = spell.targets.len().min(8);
    let mut req = 0usize;
    for m in 0..n {
        if !feasible_mode(cx, prog, spell, slot, seat, m, None)? {
            return Ok(false);
        }
        if spell.divide > 0 {
            req += target_range(offsets, n_tgt, m)
                .filter(|&i| !upto::optional(up_to, i))
                .count();
            if req > usize::from(spell.divide) {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// Whether mode `mode` of `spell` (the card in `slot`, cast by `seat`) can
/// have its targets chosen: a legal candidate for each (CR 601.2c), and one
/// to divide per target (601.2d). `promised` is `Some` for a copy, whose gift
/// is decided and whose places may keep their targets (CR 707.10c).
#[inline(never)]
pub(super) fn feasible_mode<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    prog: &dyn Program,
    spell: &Spell<'_>,
    slot: u16,
    seat: u8,
    mode: u32,
    promised: Option<bool>,
) -> Result<bool, StepError> {
    let r = target_range(
        prog.mode_targets(spell.routine),
        spell.targets.len().min(8),
        mode,
    );
    let up_to = prog.up_to_targets(spell.routine);
    let req = r.clone().filter(|&i| !upto::optional(up_to, i)).count();
    if spell.divide > 0 && req > usize::from(spell.divide) {
        return Ok(false);
    }
    let extra = promised == Some(true);
    let ignores = gx_state::mutant::on("mode-ignores-own-targets");
    for (off, t) in spell
        .targets
        .get(r.clone())
        .unwrap_or(&[])
        .iter()
        .enumerate()
    {
        let i = r.start + off;
        // 702.174m: a gift-only target exists only after a promise;
        // 115.6, 601.2c: an "up to" target may be left unchosen.
        if (!extra && t.gift_only) || t.kicked_only || upto::optional(up_to, i) {
            continue;
        }
        let found = super::candidates::feasible::joint::has_candidate(
            cx,
            spell.targets,
            i,
            (slot, (seat, 0)),
        )?;
        if !found && !ignores {
            return Ok(false);
        }
    }
    if upto::has_required_distinct_in(up_to, r.clone()) && !ignores {
        use super::candidates::feasible::joint;
        let sk = joint::inactive_mask(spell.targets, extra, 0);
        if promised.is_some() {
            return joint::copy_words(cx, spell.targets, r, (up_to, sk), slot, (seat, 0));
        }
        return joint::distinct_words(cx, spell.targets, r, up_to, sk, slot, (seat, 0));
    }
    Ok(true)
}

/// [`targets_feasible`] for a divided or a modal spell (the plain loop's
/// caller sends only those here): a modal spell needs some mode whose
/// targets exist (CR 700.2a), any other has one candidate per target and a
/// share to divide for each (601.2c, 601.2d).
#[inline(never)]
pub(super) fn feasible<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    slot: u16,
    seat: u8,
    (kicked, skip): (bool, u8),
) -> Result<bool, StepError> {
    if spell.modes != 0 {
        let prog = cx.env.derive.prog;
        return feasible_modal(cx, prog, spell, slot, seat);
    }
    // Engine point (CR 601.2b, 601.2c, 702.33d): wrong, a kicked divided spell still checks its
    // unkicked-only target.
    let kicked = kicked && !gx_state::mutant::on("divided-kicked-checks-unkicked-target");
    let up_to = cx.env.derive.prog.up_to_targets(spell.routine);
    let active = |i: usize, t: &gx_prog::spell::Target| {
        !super::candidates::feasible::joint::not_with(t, kicked)
            && !(i < 8 && (skip >> i) & 1 != 0)
            && !upto::optional(up_to, i)
    };
    let req = spell
        .targets
        .iter()
        .enumerate()
        .filter(|&(i, t)| active(i, t))
        .count();
    if spell.divide > 0 && req > usize::from(spell.divide) {
        return Ok(false);
    }
    for (i, t) in spell.targets.iter().enumerate() {
        // 702.174m: a gift-only target is only chosen after a promise;
        // 702.33g: a kicked-only one only when kicked, an unkicked-only one only unkicked;
        // 115.6, 601.2c: an "up to" target may be left unchosen.
        if !active(i, t) {
            continue;
        }
        if first_candidate(cx, t, slot, (seat, 0))?.is_none() {
            return Ok(false);
        }
    }
    // CR 115.3: a divided spell's targets are one instance of "target": each
    // required spec needs a distinct choice.
    if spell.divide > 0 && req > 1 {
        let sk = super::candidates::feasible::joint::inactive_mask(spell.targets, kicked, skip);
        if sk == 0 {
            return super::candidates::feasible::joint::distinct(
                cx,
                spell.targets,
                up_to,
                slot,
                (seat, 0),
            );
        }
        let rg = 0..spell.targets.len().min(8);
        return super::candidates::feasible::joint::distinct_words(
            cx,
            spell.targets,
            rg,
            up_to,
            sk,
            slot,
            (seat, 0),
        );
    }
    Ok(true)
}

/// Whether `buckets` (counts of feasible modes with 0..=8 targets) contains
/// `need` modes whose combined target count is at most `budget` (CR 601.2d).
pub(super) fn fits_divide(buckets: &[u8; 9], mut need: usize, budget: usize) -> bool {
    let mut sum = 0usize;
    for (cost, &cnt) in buckets.iter().enumerate() {
        let take = need.min(usize::from(cnt));
        sum += take * cost;
        need -= take;
        if need == 0 {
            return sum <= budget;
        }
    }
    false
}

/// [`targets_feasible`] for a modal spell: as many modes as it must choose
/// (`ModePick::min`, CR 700.2a) must have their targets (a mode with none
/// always does) and, when `spell.divide > 0`, fit within `spell.divide`
/// total targets (CR 601.2d).
fn feasible_modal<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    prog: &dyn Program,
    spell: &Spell<'_>,
    slot: u16,
    seat: u8,
) -> Result<bool, StepError> {
    let mut need = prog.mode_pick(spell.routine).least();
    if need == 0 {
        return Ok(true);
    }
    if spell.divide == 0 {
        for m in 0..u32::from(spell.modes).min(super::MAX_MODES) {
            if feasible_mode(cx, prog, spell, slot, seat, m, None)? {
                need -= 1;
                if need == 0 {
                    return Ok(true);
                }
            }
        }
        return Ok(false);
    }
    let offsets = prog.mode_targets(spell.routine);
    let up_to = prog.up_to_targets(spell.routine);
    let n_tgt = spell.targets.len().min(8);
    let mut buckets = [0u8; 9];
    for m in 0..u32::from(spell.modes).min(super::MAX_MODES) {
        if feasible_mode(cx, prog, spell, slot, seat, m, None)? {
            let t = target_range(offsets, n_tgt, m)
                .filter(|&i| !upto::optional(up_to, i))
                .count();
            if let Some(b) = buckets.get_mut(t) {
                *b = b.saturating_add(1);
            }
        }
    }
    Ok(fits_divide(
        &buckets,
        usize::from(need),
        usize::from(spell.divide),
    ))
}

fn copy_distinct_ok<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    up_to: u16,
    (extra, alt): (bool, u8),
    (slot, seat): (u16, u8),
) -> Result<bool, StepError> {
    use super::candidates::feasible::joint;
    if !upto::has_required_distinct(up_to) {
        return Ok(true);
    }
    let sk = joint::inactive_mask(spell.targets, extra, alt);
    let rg = 0..spell.targets.len().min(8);
    joint::copy_words(cx, spell.targets, rg, (up_to, sk), slot, (seat, 0))
}

fn copy_skip(t: &gx_prog::spell::Target, i: usize, (extra, alt): (bool, u8), up: u16) -> bool {
    ((t.gift_only || t.kicked_only) && !extra)
        || (t.unkicked_only && extra)
        || (i < 8 && (alt >> i) & 1 != 0)
        || upto::optional(up, i)
}

/// [`feasible`] for stack object `o`, a copy that already has its modes
/// (CR 707.10: it keeps them): only those modes' targets are to be chosen. A
/// place with no legal object keeps its target and does not stop another place
/// from being changed (CR 707.10c, 115.7d).
pub(crate) fn feasible_copy<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    prog: &dyn Program,
    spell: &Spell<'_>,
    o: ObjRef,
    seat: u8,
) -> Result<bool, StepError> {
    let promised = Some(super::gift::promised(cx.g, o));
    if spell.modes == 0 {
        let extra = super::announce::extra(cx.g, spell, o);
        let alt_skip = if cx.env.has_casting && !spell.targets.is_empty() {
            super::origin::inactive_alt_mask(cx.g, prog, o)
        } else {
            0
        };
        let up_to = prog.up_to_targets(spell.routine);
        let flags = (extra, alt_skip);
        for (i, t) in spell.targets.iter().enumerate() {
            if !copy_skip(t, i, flags, up_to)
                && first_candidate(cx, t, o.slot, (seat, 0))?.is_none()
            {
                return rest_may_change(cx, spell, up_to, 0..spell.targets.len(), (o.slot, seat));
            }
        }
        return copy_distinct_ok(cx, spell, up_to, (extra, alt_skip), (o.slot, seat));
    }
    if spell.divide > 0
        && count(cx.g, prog, spell, o, cx.env.has_casting) > usize::from(spell.divide)
    {
        return Ok(false);
    }
    // An unwritten word reads as one mode past any (`pick::Ranges::new`).
    let chosen = match mode_of(cx.g, o) {
        0 => 1 << 31,
        w => w,
    };
    let mut word = chosen;
    while word != 0 {
        if !feasible_mode(
            cx,
            prog,
            spell,
            o.slot,
            seat,
            word.trailing_zeros(),
            promised,
        )? {
            return modes_may_change(cx, prog, spell, chosen, (o.slot, seat));
        }
        word &= word - 1;
    }
    Ok(true)
}

/// Whether a copy with a place of `range` that has no legal object may still
/// be given new targets: another place has one (CR 707.10c, 115.7d). A range
/// whose places must differ (CR 115.3) is left as it is.
fn rest_may_change<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    up_to: u16,
    range: core::ops::Range<usize>,
    (slot, seat): (u16, u8),
) -> Result<bool, StepError> {
    // Engine point (CR 707.10c): a place with no legal object leaves the copy
    // with no new targets at all.
    if upto::has_required_distinct_in(up_to, range.clone())
        || gx_state::mutant::on("copy-gone-target-blocks-the-rest")
    {
        return Ok(false);
    }
    for t in spell.targets.get(range).unwrap_or(&[]) {
        if first_candidate(cx, t, slot, (seat, 0))?.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// [`rest_may_change`] over the chosen modes of a modal copy.
fn modes_may_change<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    prog: &dyn Program,
    spell: &Spell<'_>,
    mut word: u32,
    at: (u16, u8),
) -> Result<bool, StepError> {
    let up_to = prog.up_to_targets(spell.routine);
    while word != 0 {
        let r = target_range(
            prog.mode_targets(spell.routine),
            spell.targets.len().min(8),
            word.trailing_zeros(),
        );
        if rest_may_change(cx, spell, up_to, r, at)? {
            return Ok(true);
        }
        word &= word - 1;
    }
    Ok(false)
}

/// 601.2e: every target stack object `o` has chosen is still legal (CR
/// 700.2c: its chosen mode's alone).
pub(super) fn targets_legal<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    spell: &Spell<'_>,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let rg = range_with(cx.g, prog, spell, o, cx.env.has_casting);
    let t = targets_of(cx.g, o, rg.end());
    let by = controller(cx.g, o);
    let colours = target::source_colours(cx, o.to_u32())?;
    let each = spell.targets.iter().zip(t).enumerate().take(rg.end());
    let word = super::run::word_place(prog, spell).filter(|_| cx.env.run_words);
    for (i, (spec, v)) in each.filter(|e| rg.has(e.0) && word != Some(e.0)) {
        // CR 601.2c: an "up to" target left unchosen is no illegal target.
        if !target::legal(cx, spec, v, (by, o.to_u32()), colours)?
            && !(v == crate::exec::UNCHOSEN
                && super::candidates::upto::optional(
                    super::candidates::upto::mask_of(cx, o.slot),
                    i,
                ))
        {
            return Ok(false);
        }
    }
    if !super::candidates::total::within_cap(cx, o, spell.routine, None)? {
        return Ok(false);
    }
    super::splice::Ops(cx).targets_legal(o, spell, (by, colours))
}

/// Whether the cast frame at `at` chooses new targets for a spell already on
/// the stack or for a copy (CR 115.7, 707.10c).
fn renewing<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> bool {
    cx.read(at + super::FLAGS, 1) as u8 & super::resolving::flag::NEW_TARGETS != 0
}

/// The stage after the targets (CR 601.2d): the shares when the spell divides and has a
/// chosen target (at a place, or a pick of the run word it divides over), else the check.
fn after_targets<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    spell: &Spell<'_>,
) -> Result<Flow, StepError> {
    let prog = cx.env.derive.prog;
    // CR 115.7f, 707.10c: the division was made as the spell was cast, so new
    // targets ask no share.
    let divides = !renewing(cx, f.at as usize) || gx_state::mutant::on("new-targets-divides-again");
    if spell.divide > 0
        && divides
        && let Some(first) = super::divide::next(cx.g, (prog, cx.env.has_casting), spell, o, 0)
    {
        cx.set(f.at as usize + CURSOR, 1, first as u64)?;
        cx.set_pc(f.at, stage::DIVIDE)?;
    } else {
        cx.set_pc(f.at, stage::CHECK)?;
    }
    Ok(Flow::Continue)
}

/// The run word's pick at cursor `i` (CR 601.2c, 107.3a): asked, passed over, or, past its
/// last pick, the stage after the targets.
fn word_stage<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, spell): (ObjRef, &Spell<'_>),
    r: &super::run::Run,
    (i, seat): (usize, u8),
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    // CR 601.2f: an open word whose next target is unpayable ends, as `DONE` would.
    if i < r.total && !super::run::stops(cx, f, (o, spell), r)? {
        // CR 707.10c: a copy's pick with nothing to choose is left as it is.
        if super::run::passes(cx, (o, spell), r, i)? {
            cx.set(at + CURSOR, 1, i as u64 + 1)?;
            return Ok(Flow::Continue);
        }
        // CR 601.2c: an open word with no candidate left is not asked; the rest of
        // its picks stay unchosen, as `DONE` leaves them.
        if r.open
            && !r.keep
            && upto::only_done(|sink| {
                super::run::enumerate(cx, f, super::DecisionKind::Choose, sink)
            })?
        {
            cx.set(at + CURSOR, 1, r.total as u64)?;
            return Ok(Flow::Continue);
        }
        return Ok(ask(seat));
    }
    // CR 601.2c: a word that allows more targets asks on in a longer run.
    if super::run::grows(cx, (o, spell, false), (r, i), (seat, 0))? {
        return Ok(Flow::Continue);
    }
    after_targets(cx, f, o, spell)
}

/// Stage 2 of the `Cast` frame (CR 601.2c): the next target of the chosen
/// modes from the cursor on, skipping the targets of the modes not chosen
/// (700.2c), else 601.2d when the spell divides, else 601.2e.
pub(super) fn targets_stage<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    spell: &Spell<'_>,
    seat: u8,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let i = cx.read(at + CURSOR, 1) as usize;
    let prog = cx.env.derive.prog;
    let rg = range_with(cx.g, prog, spell, o, cx.env.has_casting);
    let main = spell.targets.len().min(8);
    // CR 601.2c, 107.3a: an X-bounded word's own place is never decided; its picks
    // follow the other places, X of them.
    let run = super::run::of_obj(cx, (o, spell), at)?;
    let i = match &run {
        Some(r) if i == r.place => {
            cx.set(at + CURSOR, 1, i as u64 + 1)?;
            i + 1
        }
        _ => i,
    };
    // CR 601.2c, 700.2c: a run word's own place is never decided as a fixed target, even
    // when an earlier place (of another mode or an unkicked-only branch) was skipped.
    let rg = match &run {
        Some(r) => rg.without(1 << r.place),
        _ => rg,
    };
    if let Some(r) = &run
        && i >= r.start
    {
        return word_stage(cx, f, (o, spell), r, (i, seat));
    }
    let Some(next) = rg
        .next_from(i)
        .or_else(|| super::splice::next_target(cx.g, prog, o, main, i))
    else {
        // CR 700.2c, 601.2c: the picks follow the last place, which need not follow an
        // active fixed target (e.g. a modal word, or a kicked run word after an unkicked-only
        // place). Engine point: the stage ends without jumping to the run word's picks.
        let jump = !gx_state::mutant::on("modal-run-word-picks-skipped");
        if let Some(r) = run.filter(|_| jump) {
            cx.set(at + CURSOR, 1, r.start as u64)?;
            return Ok(Flow::Continue);
        }
        return after_targets(cx, f, o, spell);
    };
    if next != i {
        cx.set(at + CURSOR, 1, next as u64)?;
    }
    // CR 115.7d, 707.10c: new targets replace the ones the spell has; a place
    // left unchosen as it was cast stays so, and the number is not raised.
    if renewing(cx, at)
        && targets_of(cx.g, o, next + 1)
            .get(next)
            .is_some_and(|&v| v == crate::exec::UNCHOSEN)
        && !gx_state::mutant::on("new-targets-adds-one")
    {
        cx.set(at + CURSOR, 1, next as u64 + 1)?;
        return Ok(Flow::Continue);
    }
    // CR 707.10c: a copy's target with nothing to choose is left as it is.
    if super::resolving::nothing_to_choose(cx, f, o)? {
        cx.set(at + CURSOR, 1, next as u64 + 1)?;
        return Ok(Flow::Continue);
    }
    // CR 601.2c: an "up to" target with nothing left to choose is not asked;
    // it and the rest of its word stay unchosen, as `DONE` leaves them. Only
    // an "up to" place lists that `DONE` (a copy keeping its target by `DONE`
    // alone went on above), so a required target is asked without a listing.
    let up_to = next >= spell.targets.len() || upto::optional(upto::mask_of(cx, o.slot), next);
    if up_to && upto::only_done(|sink| super::enumerate(cx, f, super::DecisionKind::Choose, sink))?
    {
        resume_done(cx, f)?;
        return Ok(Flow::Continue);
    }
    match super::chosen_by(cx, f) {
        Some(at) => super::chooser::asked(cx, at, seat).map(ask),
        None => Ok(ask(seat)),
    }
}

/// Answers the target at the cursor `DONE` unasked, as `cast::resume` would
/// (CR 601.2c): a copy's target it keeps, else an "up to" word left unchosen.
fn resume_done<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    if super::resolving::keep_by_done(cx, f, upto::DONE)? {
        return Ok(());
    }
    super::splice::Ops(cx).answer_done_or_upto(f.at as usize, super::OBJ, upto::DONE)
}

/// The surcharge stack object `o`'s chosen modes add to its total (CR
/// 702.120a, 601.2f): `ModePick::surcharge` once for each mode past the
/// first; `None` for a spell that is not modal (one test) or adds nothing.
pub(super) fn surcharge<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    spell: &Spell<'_>,
    o: ObjRef,
) -> Option<gx_prog::spell::Pips> {
    if spell.modes == 0 {
        return None;
    }
    surcharge_modal(g, prog, spell, o)
}

/// [`surcharge`] of a modal spell, out of line.
#[inline(never)]
fn surcharge_modal<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    spell: &Spell<'_>,
    o: ObjRef,
) -> Option<gx_prog::spell::Pips> {
    let pick = prog.mode_pick(spell.routine);
    let word = mode_of(g, o);
    let extra = extra_of(prog, spell.routine, pick, word);
    (extra != [0; 8]).then_some(extra)
}

/// What the modes of `word` add to a spell's total (CR 702.120a, 700.2h,
/// 702.172a, 601.2f): the pick's surcharge once for each mode past the first,
/// and each chosen mode's own cost (`Program::mode_costs`).
pub(super) fn extra_of(
    prog: &dyn Program,
    routine: u16,
    pick: gx_prog::spell::ModePick,
    word: u32,
) -> gx_prog::spell::Pips {
    // Engine point (CR 702.120a): the escalate cost is paid for the first
    // mode as well, not only for each mode beyond it.
    let first = u32::from(gx_state::mutant::on("escalate-first-mode-pays"));
    let n = u8::try_from(word.count_ones().saturating_sub(1) + first).unwrap_or(u8::MAX);
    // Engine point (CR 702.120a): wrong, the surcharge is never charged.
    let n = if gx_state::mutant::on("escalate-surcharge-free") {
        0
    } else {
        n
    };
    let mut sum = pick.surcharge.map(|p| p.saturating_mul(n));
    for (m, cost) in prog.mode_costs(routine).iter().enumerate() {
        // Engine point (CR 702.172a): a chosen spree mode's cost is not added.
        if word.checked_shr(m as u32).unwrap_or(0) & 1 != 0
            && !gx_state::mutant::on("spree-mode-cost-unpaid")
        {
            for (s, c) in sum.iter_mut().zip(cost) {
                *s = s.saturating_add(*c);
            }
        }
    }
    sum
}
