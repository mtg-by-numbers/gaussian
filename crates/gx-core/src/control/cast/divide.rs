//! `gx-core::control::cast::divide`: the amount a spell divides among its targets
//! (CR 601.2d) and the shares of a run word's picks.
//!
//! "X damage divided as you choose among any number of target creatures": the amount and the
//! most targets are one number ([`DIVIDE_WORD`]), since each target takes at least 1. The run
//! word reads it ([`run::allowed`]) while the targets and shares are announced; nothing changes
//! between 601.2c and 601.2d. The shares are kept on the stack, so the division stands whatever
//! the number is as the spell resolves.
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

use gx_prog::spell::{DIVIDE_AT_MOST, DIVIDE_CAP, DIVIDE_READ, DIVIDE_WORD, Spell};
use gx_state::event::{EmitStore, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::Program;

use super::{Ctx, GameStore, StepError};

/// The most entries of a targets run an amount is divided over: a choice run holds the mode
/// word and two shares in each other word.
pub(super) const MAX_SHARES: usize = 2 * (stack_word::MAX_RUN - 1);
const _: () = assert!(stack_word::run_words(MAX_SHARES) == stack_word::MAX_RUN);
const _: () = assert!(MAX_SHARES < u64::BITS as usize);

/// The amount `spell`, stack object `o` of `seat`, divides (CR 601.2d, 602.2b, 603.3d): its constant,
/// or the most targets its run word allows (`run::allowed`, which says what `ability` and `at` are).
pub(in crate::control) fn total<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (spell, ability): (&Spell<'_>, bool),
    (o, seat): (ObjRef, u8),
    at: Option<usize>,
) -> Result<u16, StepError> {
    if spell.divide & DIVIDE_READ == 0 {
        return Ok(spell.divide);
    }
    let word = spell.divide & !DIVIDE_AT_MOST == DIVIDE_WORD || spell.divide & DIVIDE_CAP != 0;
    if !word {
        return Ok(0);
    }
    super::run::allowed(cx, (o, seat), (spell, ability), at)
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

/// The most picks the run word of `spell` takes for the amount it divides (CR 601.2d): each target
/// takes at least 1 of a constant, so no more than it; the word itself bounds an amount it reads
/// ([`DIVIDE_WORD`]); unbounded for a spell dividing nothing.
pub(in crate::control) fn run_cap(spell: &Spell<'_>) -> usize {
    let most = match spell.divide {
        0 => return usize::MAX,
        n if n & (DIVIDE_READ | DIVIDE_CAP) == DIVIDE_READ | DIVIDE_CAP => {
            // Engine point (CR 601.2d): wrong, the fixed target cap on a variable-total division
            // is ignored.
            if gx_state::mutant::on("divided-cap-ignored") {
                usize::MAX
            } else {
                usize::from(n & 0xFF)
            }
        }
        n if n & DIVIDE_READ != 0 => usize::MAX,
        n => usize::from(n),
    };
    // Engine point (CR 601.2c, 601.2d): the old spread, the word held to seven places.
    if gx_state::mutant::on("divided-run-held-to-seven") {
        return most.min(7);
    }
    most
}
