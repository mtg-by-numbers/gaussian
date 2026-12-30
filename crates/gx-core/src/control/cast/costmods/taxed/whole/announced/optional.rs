//! `gx-core::control::cast::costmods::taxed::whole::announced::optional`: the kicker, entwine, gift
//! and alternative cost of a cast, without those after which no target it needs can be paid for
//! (CR 118.9, 601.2b, 601.2f, 601.2h, 702.33a, 702.42a, 702.174a).
//!
//! They are announced before the modes, so of a modal spell each mode that could follow is asked
//! about. What cannot be read is not told, and the choice stays.
//!
//! Design: [05-cast-resolve.md](../../../../../../../../../docs/hld/05-cast-resolve.md#target-dependent-costs).

use gx_prog::casting::Casting;
use gx_prog::spell::{Pips, Spell};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::super::super::super::modes::several::by_kick;
use super::super::super::super::super::modes::{all_modes, extra_of, target_range};
use super::super::super::super::super::{FLAGS, MAX_MODES, flag};
use super::super::super::Asker;
use super::{Asking, Then};
use crate::control::{Ctx, FrameRef, GameStore, StepError};

/// Engine point (CR 601.2b, 601.2f, wrong): what a target adds is not asked about when a kicker, an
/// entwine cost, a gift or an alternative cost is announced.
fn unread() -> bool {
    gx_state::mutant::on("target-tax-optional-cost-unread")
}

fn plus(mut a: Pips, b: &Pips, times: u8) -> Pips {
    for (n, p) in a.iter_mut().zip(b) {
        *n = n.saturating_add(p.saturating_mul(times));
    }
    a
}

/// Whether no choice of modes and targets can be paid for once `more` is owed.
fn no_targets<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    q: &mut Asking<'_>,
    more: Pips,
) -> Result<bool, StepError> {
    let spell = q.cast.spell;
    let n = spell.targets.len().min(8);
    if spell.modes == 0 {
        return q.refuses(cx, 0..n, (more, 0));
    }
    let prog = cx.env.derive.prog;
    let pick = prog.mode_pick(spell.routine);
    if pick.min == 0 {
        return Ok(false);
    }
    let offsets = prog.mode_targets(spell.routine);
    for m in (0..MAX_MODES).filter(|m| all_modes(spell) >> m & 1 != 0) {
        let at = target_range(offsets, n, m);
        // One mode and its own cost are the least that is chosen (CR 700.2a, 700.2h).
        let more = plus(more, &extra_of(prog, spell.routine, pick, 1 << m), 1);
        if at.is_empty() || !q.refuses(cx, at, (more, 0))? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// How many times, at most `most`, the kicker, multikicker or entwine cost `rec` can be paid beside
/// what the targets add (CR 702.33a, 702.33c, 702.42a): one time more only costs more.
#[inline(never)]
pub(in crate::control::cast) fn kicks<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, spell): (ObjRef, &Spell<'_>),
    rec: &Casting,
    mut most: u8,
) -> Result<u8, StepError> {
    if most == 0 || unread() {
        return Ok(most);
    }
    let then = Then {
        kicked: !rec.entwine(),
        ..Then::SAME
    };
    let Some(mut q) = Asking::then_before_x(cx, (f, o), spell, then) else {
        return Ok(most);
    };
    q.ask = q.ask.map(Asker::keeping);
    let prog = cx.env.derive.prog;
    let mut refuses = |cx: &mut Ctx<'_, '_, J, L, G, C>, times: u8| {
        let more = plus([0; 8], &rec.pips, times);
        if !rec.entwine() {
            // CR 700.2: a paid cost can ask for every mode, or for none.
            let least = by_kick(prog, spell.routine, true).map(|p| p.least());
            return match least {
                Some(0) => Ok(false),
                Some(all) if all == spell.modes => {
                    q.refuses(cx, 0..spell.targets.len().min(8), (more, 0))
                }
                _ => no_targets(cx, &mut q, more),
            };
        }
        let pick = prog.mode_pick(spell.routine);
        let all = extra_of(prog, spell.routine, pick, all_modes(spell));
        let n = spell.targets.len().min(8);
        q.refuses(cx, 0..n, (plus(more, &all, 1), 0))
    };
    if !refuses(cx, most)? {
        return Ok(most);
    }
    most -= 1;
    let mut lo = 0;
    while lo < most {
        let mid = lo + (most - lo).div_ceil(2);
        if refuses(cx, mid)? {
            most = mid - 1;
        } else {
            lo = mid;
        }
    }
    Ok(lo)
}

/// Whether the targets that a gift adds once `promised`, or those of its spell without a promise,
/// cannot be paid for (CR 702.174a, 702.174m).
#[inline(never)]
pub(in crate::control::cast) fn gift<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, spell): (ObjRef, &Spell<'_>),
    promised: bool,
) -> Result<bool, StepError> {
    if unread() || !spell.targets.iter().any(|t| t.gift_only) {
        return Ok(false);
    }
    let then = Then {
        gift: promised,
        ..Then::SAME
    };
    match Asking::then_before_x(cx, (f, o), spell, then) {
        Some(mut q) => no_targets(cx, &mut q, [0; 8]),
        None => Ok(false),
    }
}

/// Of the mana cost and the alternative cost, each payable without what the targets add, the only one
/// that can be paid with it (CR 118.9, 601.2b): whether it is the alternative one. `None`: both can,
/// or it is not known.
#[inline(never)]
pub(in crate::control::cast) fn only_cost<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, spell): (ObjRef, &Spell<'_>),
) -> Result<Option<bool>, StepError> {
    let at = f.at as usize + FLAGS;
    let fl = cx.read(at, 1);
    let mut no = [false; 2];
    for (alt, no) in no.iter_mut().enumerate() {
        if alt == 1 {
            cx.set(at, 1, fl | u64::from(flag::ALT))?;
        }
        let r = refused(cx, f, (o, spell));
        cx.set(at, 1, fl)?;
        *no = r?;
    }
    Ok((no[0] != no[1]).then_some(no[0]))
}

/// Whether the cost that frame `f` names now can surely not be paid with what the targets add (CR 601.2f, 601.2h).
#[inline(never)]
pub(in crate::control::cast) fn refused<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, spell): (ObjRef, &Spell<'_>),
) -> Result<bool, StepError> {
    // A kicker, still to come, can take a target away (CR 702.33g).
    if unread() || spell.targets.iter().any(|t| t.unkicked_only) {
        return Ok(false);
    }
    let q = Asking::then_before_x(cx, (f, o), spell, Then::SAME);
    q.map_or(Ok(false), |mut q| no_targets(cx, &mut q, [0; 8]))
}
