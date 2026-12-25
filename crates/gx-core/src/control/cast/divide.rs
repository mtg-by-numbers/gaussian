//! `gx-core::control::cast::divide`: a divided spell whose amount is read as
//! it is cast (CR 601.2d, 208.1; `gx_prog::spell::DIVIDE_MAX_POWER`).
//!
//! "N damage divided as you choose among any number of target creatures,
//! where N is the greatest power among creatures you control": the amount is
//! the greatest power among the creatures the caster controls, read while the
//! targets and shares are announced (nothing changes between 601.2c and
//! 601.2d). Each target takes at least 1 (CR 601.2d), so no more targets are
//! chosen than the amount: at the target stage only `DONE` follows the
//! target that makes their number equal it (an amount of 0 chooses none).
//!
//! Cost: a spell whose `divide` has no [`DIVIDE_READ`] bit pays one test.
//!
//! Over a run word (#4344 design B, slice 5; 05 "X-bounded target word past eight places"):
//! a divided spell whose word is one place and a run word takes its shares at the run's
//! picks, not its places. The run holds no more picks than the amount ([`run_cap`]), each
//! chosen pick is asked its share in entry order ([`next`], [`run_split`]), and share `e`
//! is the share of the targets run's entry `e` ([`words`] sizes the choice run to the
//! targets run), so the shares of all picks sum to the amount (CR 601.2c, 601.2d). The
//! choice run holds the shares of [`MAX_SHARES`] entries; more is a counted stall.
//! A spell that divides nothing, or divides over places, pays one `divide` test and one
//! `Program::run_word` read here.

use gx_prog::spell::{DIVIDE_MAX_POWER, DIVIDE_READ, Spell};
use gx_state::event::{EmitStore, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::{Buffer, Program, ViewId};

use super::{Ctx, GameStore, StepError};

/// The most entries of a targets run an amount is divided over: a choice run holds the mode
/// word and two shares in each other word.
pub(super) const MAX_SHARES: usize = 2 * (stack_word::MAX_RUN - 1);
const _: () = assert!(stack_word::run_words(MAX_SHARES) == stack_word::MAX_RUN);
const _: () = assert!(MAX_SHARES < u64::BITS as usize);

/// The amount `spell` divides when `seat` casts it (CR 601.2d): its constant,
/// or the number it reads now.
pub(in crate::control) fn total<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    seat: u8,
) -> Result<u16, StepError> {
    if spell.divide & DIVIDE_READ == 0 {
        return Ok(spell.divide);
    }
    if spell.divide != DIVIDE_MAX_POWER {
        return Ok(0);
    }
    cx.pull(ViewId::Chars)?;
    let v = cx.d.view();
    let r = cx.g.regions();
    let bf = zone::battlefield(r.n);
    let mut most = 0i16;
    for (i, s) in r.slots.iter().enumerate() {
        if s.zone == bf
            && s.status & status::PHASED_OUT == 0
            && chars::get(&v, i).is_some_and(|e| e.controller() == seat)
        {
            most = most.max(chars::power(&v, i).unwrap_or(0));
        }
    }
    Ok(u16::try_from(most).unwrap_or(0))
}

/// Whether target `i` of stack object `o` may not be chosen: the spell reads
/// its amount and the targets before `i` already number it (CR 601.2d). Only
/// `DONE` is then offered or taken.
pub(super) fn capped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    o: ObjRef,
    seat: u8,
    i: usize,
) -> Result<bool, StepError> {
    if spell.divide & DIVIDE_READ == 0 {
        return Ok(false);
    }
    let chosen = super::targets_of(cx.g, o, i.min(8))
        .iter()
        .take(i)
        .filter(|&&t| t != crate::exec::UNCHOSEN)
        .count();
    Ok(chosen >= usize::from(total(cx, spell, seat)?))
}

/// The entry where the picks of `spell`'s run word start, when it divides over one.
fn run_start(prog: &dyn Program, spell: &Spell<'_>) -> Option<usize> {
    if spell.divide == 0 {
        return None;
    }
    usize::from(prog.run_word(spell.routine)).checked_sub(1)
}

/// The chosen picks of stack object `o`'s targets run from entry `start`: bit `e` for entry `e`.
fn picks<G: EmitStore + ?Sized>(g: &mut G, o: ObjRef, start: usize) -> u64 {
    let (ts, n) = super::targets_run(g, o);
    // Engine point (CR 601.2d, wrong): the picks past the first 32 entries take no share.
    let n = if gx_state::mutant::on("shares-end-at-thirty-two") {
        n.min(32)
    } else {
        n.min(MAX_SHARES)
    };
    (start..n)
        .filter(|&e| ts.get(e).is_some_and(|&v| v != stack_word::UNCHOSEN))
        .fold(0u64, |m, e| m | 1 << e)
}

/// The next target at or after `from` of stack object `o` that takes a share (CR 601.2d): a
/// chosen pick of the run word `spell` divides over, else a chosen place.
pub(in crate::control) fn next<G: EmitStore + ?Sized>(
    g: &mut G,
    (prog, check_alt): (&dyn Program, bool),
    spell: &Spell<'_>,
    o: ObjRef,
    from: usize,
) -> Option<usize> {
    let Some(start) = run_start(prog, spell) else {
        return super::modes::divided(g, prog, spell, o, check_alt).next_from(from);
    };
    let rest = picks(g, o, start) & u64::MAX.checked_shl(from as u32).unwrap_or(0);
    (rest != 0).then(|| rest.trailing_zeros() as usize)
}

/// Where the share stage's cursor rests once every share is given: past the run's last
/// entry for a spell that divides over a run word, else past its places.
pub(in crate::control) fn end<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    spell: &Spell<'_>,
    o: ObjRef,
) -> usize {
    match run_start(prog, spell) {
        Some(_) => stack_word::MAX_RUN.max(super::targets_run(g, o).1),
        None => spell.targets.len().min(8),
    }
}

/// For the share of the run pick at entry `i` (CR 601.2d): the shares the picks before it
/// were given, and how many chosen picks follow it; none when `spell` divides over places.
pub(in crate::control) fn run_split<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    spell: &Spell<'_>,
    o: ObjRef,
    i: usize,
) -> Option<(u16, u16)> {
    let m = picks(g, o, run_start(prog, spell)?);
    let given = (0..i.min(MAX_SHARES))
        .filter(|&k| m >> k & 1 != 0)
        .map(|k| super::share_of(g, o, k))
        .sum();
    let after = m.checked_shr(i as u32 + 1).unwrap_or(0).count_ones() as u16;
    Some((given, after))
}

/// The choice-pool words stack object `o` of `spell` writes its shares into: a run it
/// already has keeps its count; a spell dividing over a run word has a share per entry of
/// its targets run (CR 601.2d); else `announce::choice_words`.
pub(in crate::control) fn words<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    spell: &Spell<'_>,
    o: ObjRef,
) -> u8 {
    if run_start(prog, spell).is_none() {
        return super::announce::choice_words(spell);
    }
    let r = g.regions();
    if let Some((_, n)) = r
        .slots
        .get(usize::from(o.slot))
        .and_then(|s| stack_word::run(s.choice_at))
    {
        return n as u8;
    }
    stack_word::run_words(super::targets_run(g, o).1) as u8
}

/// The most picks the run word of `spell` takes as `seat` casts it (CR 601.2d): each target
/// takes at least 1 of the amount, so no more than it; unbounded for a spell dividing nothing.
pub(in crate::control) fn run_cap<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    seat: u8,
) -> Result<usize, StepError> {
    if spell.divide == 0 || gx_state::mutant::on("divide-read-uncapped") {
        return Ok(usize::MAX);
    }
    let most = usize::from(total(cx, spell, seat)?);
    // Engine point (CR 601.2c, 601.2d): the old spread, the word held to seven places.
    if gx_state::mutant::on("divided-run-held-to-seven") {
        return Ok(most.min(7));
    }
    Ok(most)
}
