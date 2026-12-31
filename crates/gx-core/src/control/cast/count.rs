//! `gx-core::control::cast::count`: a target word whose number the announced
//! X bounds (CR 601.2c, 107.3a; `Program::target_counts`).
//!
//! The front spreads "X target ..." and "up to X target ..." over the places
//! the other targets leave of eight, as an "up to" word (`candidates::upto`);
//! the count mask says which places X bounds. X is announced first (CR 601.2b)
//! and read from the frame. At place `k` of the word the target is [`Bound::Capped`]
//! when `k >= X` under a cap (only `DONE` follows), [`Bound::Below`] when `k < X`
//! under a minimum (`DONE` is not offered), else [`Bound::Free`]. X is announced
//! only up to the word's legal candidates ([`window`], CR 601.2c, 734).
//!
//! Cost: a spell with no count mask pays one `Program::target_counts` read at a
//! target decision.

use gx_prog::filter::needs;
use gx_prog::spell::Spell;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::trigger;
use super::candidates::{self, upto};
use super::{Ctx, GameStore, StepError, X_AT};

/// How the announced X bounds a target at its place in its word.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Bound {
    Free,
    Below,
    Capped,
}

/// Engine point (CR 601.2c): a word X bounds is not capped at X.
pub(crate) fn ignores_max() -> bool {
    gx_state::mutant::on("target-count-ignores-max")
}

/// Engine point (CR 601.2c): `DONE` is offered below X.
pub(crate) fn done_early() -> bool {
    gx_state::mutant::on("target-count-done-early")
}

/// Engine point (CR 608.2b): a word X bounds with one target gone acts on none.
pub(crate) fn any_gone_fizzles() -> bool {
    gx_state::mutant::on("target-count-any-gone-fizzles")
}

/// The first target of the word of target `i` under up-to mask `up_to`.
fn first(up_to: u16, mut i: usize) -> usize {
    while i > 0 && upto::continues(up_to, i) {
        i -= 1;
    }
    i
}

/// The bound on target `i` of the spell with routine `routine` whose frame
/// is at `at`, given the announced `x`.
#[inline(always)]
pub(crate) fn bound<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    routine: u16,
    at: usize,
    i: usize,
) -> Bound {
    let prog = cx.env.derive.prog;
    let counts = prog.target_counts(routine);
    if counts == 0 || i >= 8 {
        return Bound::Free;
    }
    let place = i - first(prog.up_to_targets(routine), i);
    let x = cx.read(at + X_AT, 2) as usize;
    if counts >> i & 1 != 0 && place >= x && !ignores_max() {
        Bound::Capped
    } else if counts >> (8 + i) & 1 != 0 && place < x && !done_early() {
        Bound::Below
    } else {
        Bound::Free
    }
}

/// Whether target `i` of `spell` lies at or past the count its word reads from
/// the game (`Program::trigger_count`, CR 601.2c, 602.2b): the count ops run
/// under stack object `o`'s context as the target is chosen, never kept, and
/// the word ends where they say. `ability`: an activated ability, else a spell.
pub(crate) fn read_capped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    (o, seat, ability): (ObjRef, u8, bool),
    i: usize,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let Some(read) = prog.trigger_count(spell.routine) else {
        return Ok(false);
    };
    let start = usize::from(read.start);
    let end = upto::word_end(
        prog.up_to_targets(spell.routine),
        start,
        spell.targets.len().min(8),
    );
    if !(start..end).contains(&i) {
        return Ok(false);
    }
    let have = trigger::count::read_count(cx, (o, seat), (ability, spell), read)?;
    Ok(i - start >= have)
}

/// How many legal candidates the word of `spell` at place `i` has, counted to `places`
/// (CR 601.2c). X is announced before the targets (CR 601.2b), so a word that reads an
/// earlier target takes the choice there that leaves it the most.
fn fillable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (spell, i): (&Spell<'_>, usize),
    at: (u16, u8, u32),
    places: usize,
) -> Result<usize, StepError> {
    if cx.env.target_totals
        && let Some(have) = candidates::total::max_picks(cx, (spell, i), at, places)?
    {
        return Ok(have);
    }
    let mut have = 0usize;
    match spell.targets.get(i) {
        Some(t) if t.filter.needs & needs::TARGETS != 0 => {
            let joint = (spell.targets, i);
            have = candidates::feasible::joint::most(cx, joint, (at.0, (at.1, at.2)), places)?;
        }
        Some(t) => candidates::candidates(cx, t, at.0, (at.1, at.2), |_| {
            have += 1;
            have < places
        })?,
        None => {}
    }
    Ok(have)
}

/// Engine point (CR 601.2c): an "up to X" word's X is held to the picks its run
/// holds, as though it needed that many targets. `hi` unchanged otherwise.
pub(super) fn held_to_room<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    hi: u16,
) -> u16 {
    if !gx_state::mutant::on("open-x-held-to-run-room") || !cx.env.run_words {
        return hi;
    }
    let word = usize::from(cx.env.derive.prog.run_word(spell.routine));
    match word.checked_sub(1) {
        Some(start) => hi.min(super::run::room(start) as u16),
        None => hi,
    }
}

/// The X of window `w` (64 values from `64 * w`) that the word of `spell`
/// whose number X sets can still fill: X is at most the word's places and
/// the legal candidates of its target spec (CR 601.2c). `!0` when no word has
/// a minimum. `word` is the targets of modes not announced yet, when the caller asks
/// about some; else the chosen modes' are read.
pub(super) fn window_for<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    at: (u16, u8, u32),
    w: u16,
    (kicked, word): (bool, Option<super::modes::Picked>),
) -> Result<u64, StepError> {
    let prog = cx.env.derive.prog;
    let counts = prog.target_counts(spell.routine);
    let mut m = !0u64;
    if counts >> 8 == 0 {
        return Ok(m);
    }
    let up_to = prog.up_to_targets(spell.routine);
    let n = spell.targets.len().min(8);
    // CR 700.2c: only the chosen modes' targets are chosen, so a word of a
    // mode left unchosen leaves X alone (modes are announced before X).
    let picked = (spell.modes > 0 && word.is_none())
        .then(|| {
            let incarnation = cx.g.regions().slots.get(usize::from(at.0))?.incarnation;
            let o = ObjRef {
                slot: at.0,
                incarnation,
            };
            Some(super::modes::range_with(cx.g, prog, spell, o, false))
        })
        .flatten()
        .or(word);
    let has_kick = super::announce::has_kick_targets(spell);
    let mut i = 0;
    while i < n {
        let end = upto::word_end(up_to, i, n);
        let skip_kick = has_kick
            && spell
                .targets
                .get(i)
                .is_some_and(|t| (kicked && t.unkicked_only) || (!kicked && t.kicked_only));
        if counts >> (8 + i) & 1 != 0
            && !skip_kick
            && (picked.is_none_or(|p| p.has(i))
                || gx_state::mutant::on("target-count-window-ignores-mode"))
        {
            // CR 601.2c, 107.3: an X-bounded word of one place is offered every candidate;
            // an X past the run's room stalls once announced (D6, `run::of`).
            let run = if cx.env.run_words {
                prog.run_word(spell.routine)
            } else {
                0
            };
            let places = run
                .checked_sub(1)
                .map_or(end - i, |start| super::run::offered(usize::from(start), w));
            // CR 601.2d: a divided spell with a fixed total (e.g. 8 divided among X targets)
            // cannot choose X greater than that total, since each target must receive at least 1.
            let places = if gx_state::mutant::on("divided-x-ignores-total-cap") {
                places
            } else {
                places.min(super::divide::run_cap(spell))
            };
            let have = fillable(cx, (spell, i), at, places)?;
            // X values 0..=have are fillable; the window holds `64 * w..`.
            let lo = usize::from(w) * 64;
            let keep = (have + 1).saturating_sub(lo).min(64);
            m &= if keep >= 64 { !0 } else { (1u64 << keep) - 1 };
        }
        i = end;
    }
    Ok(m)
}
