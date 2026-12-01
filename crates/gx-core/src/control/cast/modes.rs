//! `gx-core::control::cast::modes`: a modal spell's modes and their own
//! targets (CR 700.2, 700.2a, 700.2c, 601.2b, 601.2c, 608.2b).
//!
//! A modal spell's targets are one list, its modes' in order
//! (`Program::mode_targets` gives the first index of each mode, then one
//! past the last). Only the chosen mode's targets are chosen (601.2c) and
//! only they decide whether the spell resolves (608.2b), so every site that
//! walks a spell's targets walks [`range`] instead. A mode is listed at
//! 601.2b only when its targets can be chosen, so a listed cast reaches
//! stage 8 (the header of `cast.rs`).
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

use super::super::{Ctx, GameStore, StepError};
use super::candidates::{first_candidate, targets_feasible};
use super::{controller, mode_of, targets_of};
use crate::target;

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

/// The target indices of stack object `o`'s chosen mode (CR 601.2b: the
/// least bit of its mode word), all of a spell's that is not modal.
pub(crate) fn range<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    spell: &Spell<'_>,
    o: ObjRef,
) -> Range<usize> {
    if spell.modes == 0 {
        return 0..spell.targets.len().min(8);
    }
    modal_range(g, prog, spell, o)
}

/// [`range`] of a modal spell, kept out of line so a spell that is not
/// modal pays one test.
#[inline(never)]
fn modal_range<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    spell: &Spell<'_>,
    o: ObjRef,
) -> Range<usize> {
    target_range(
        prog.mode_targets(spell.routine),
        spell.targets.len().min(8),
        mode_of(g, o).trailing_zeros(),
    )
}

/// How many targets stack object `o` has: its chosen mode's (CR 608.2b).
pub(crate) fn count<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    spell: &Spell<'_>,
    o: ObjRef,
) -> usize {
    range(g, prog, spell, o).len()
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

/// Whether mode `mode` of `spell` (the card in `slot`, cast by `seat`) can
/// have its targets chosen: a legal candidate for each (CR 601.2c), and one
/// to divide per target (601.2d).
#[inline(never)]
pub(super) fn feasible_mode<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    prog: &dyn Program,
    spell: &Spell<'_>,
    slot: u16,
    seat: u8,
    mode: u32,
) -> Result<bool, StepError> {
    let r = target_range(
        prog.mode_targets(spell.routine),
        spell.targets.len().min(8),
        mode,
    );
    if spell.divide > 0 && r.len() > usize::from(spell.divide) {
        return Ok(false);
    }
    for t in spell.targets.get(r).unwrap_or(&[]) {
        if first_candidate(cx, t, slot, (seat, 0))?.is_none() {
            return Ok(false);
        }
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
) -> Result<bool, StepError> {
    if spell.modes != 0 {
        let prog = cx.env.derive.prog;
        return feasible_modal(cx, prog, spell, slot, seat);
    }
    if spell.divide > 0 && spell.targets.len() > usize::from(spell.divide) {
        return Ok(false);
    }
    for t in spell.targets {
        if first_candidate(cx, t, slot, (seat, 0))?.is_none() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// [`targets_feasible`] for a modal spell: some mode must have its targets
/// (a mode with none always does).
fn feasible_modal<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    prog: &dyn Program,
    spell: &Spell<'_>,
    slot: u16,
    seat: u8,
) -> Result<bool, StepError> {
    for m in 0..u32::from(spell.modes).min(super::MAX_MODES) {
        if feasible_mode(cx, prog, spell, slot, seat, m)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// [`feasible`] for stack object `o`, a copy that already has its mode
/// (CR 707.10: it keeps it): only that mode's targets are to be chosen.
pub(crate) fn feasible_copy<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    prog: &dyn Program,
    spell: &Spell<'_>,
    o: ObjRef,
    seat: u8,
) -> Result<bool, StepError> {
    if spell.modes == 0 {
        return targets_feasible(cx, spell, o.slot, seat);
    }
    let mode = mode_of(cx.g, o).trailing_zeros();
    feasible_mode(cx, prog, spell, o.slot, seat, mode)
}

/// 601.2e: every target stack object `o` has chosen is still legal (CR
/// 700.2c: its chosen mode's alone).
pub(super) fn targets_legal<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    spell: &Spell<'_>,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let rg = range(cx.g, prog, spell, o);
    let t = targets_of(cx.g, o, rg.end);
    let by = controller(cx.g, o);
    let colours = target::source_colours(cx, o.to_u32())?;
    for (spec, v) in spell.targets.iter().zip(t).take(rg.end).skip(rg.start) {
        if !target::legal(cx, spec, v, (by, o.to_u32()), colours)? {
            return Ok(false);
        }
    }
    Ok(true)
}
