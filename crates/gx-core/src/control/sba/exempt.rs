//! `gx-core::control::sba::exempt`: permanents the "legend rule" doesn't apply to (CR 704.5j).
//!
//! The candidates of the rule (`gx_view::sba_cand`) are the groups of legendary permanents with one name
//! and one controller. A permanent can say that the rule doesn't apply to some of them
//! (`player_rule::kind::NO_LEGEND_RULE`): such a one is in no group, so it is neither put into a
//! graveyard nor kept, and the rest of its group counts without it. Only a program with such a rule
//! asks (`gx_prog::rare::WIDE_RULE`). One can say as well that some planeswalkers aren't put into a graveyard
//! for having loyalty 0 (`player_rule::kind::KEEPS_AT_ZERO_LOYALTY`, CR 704.5i): they leave the set of that check
//! alone.

use super::{
    Ctx, FullLog, GameStore, H, Journal, MAX_SET, SETS, StepError, ViewId, bits, obj, put_bit,
    sba_cand,
};
use crate::control::player_rules;
use gx_prog::player_rule::kind;
use gx_state::rng::ChanceSource;
use gx_view::derive::Facts;
use gx_view::derive::{Buffer, Program, View};

/// Summary bits of the legend rule's check and that of loyalty 0.
pub(super) const MASK: u32 = 1 << obj::LEGEND | LOYALTY;
const LOYALTY: u32 = 1 << obj::LOYALTY;

/// Whether some card may say that the rule doesn't apply.
#[inline]
pub(super) fn possible(prog: &dyn Program) -> bool {
    prog.rare() & gx_prog::rare::WIDE_RULE != 0
}

/// The legendary permanents the rule doesn't apply to now, by slot. The caller has pulled `chars`.
pub(super) fn set<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> [u8; MAX_SET] {
    let mut out = [0u8; MAX_SET];
    let prog = cx.env.derive.prog;
    if !possible(prog) {
        return out;
    }
    let hi = usize::from(cx.g.regions().header.slot_high);
    let v = cx.d.view();
    for si in 0..hi {
        if sba_cand::legend_key(&cx.g.facts(), &v, si).is_some()
            && player_rules::names_object(prog, cx.g, &v, kind::NO_LEGEND_RULE, si)
        {
            put_bit(&mut out, si, true);
        }
    }
    out
}

/// [`sba_cand::legend_key`] of slot `si`, `None` for a permanent of `free`.
pub(super) fn key(
    free: &[u8; MAX_SET],
    f: &Facts<'_>,
    v: &View<'_>,
    si: usize,
) -> Option<(u32, u8)> {
    // Engine point (CR 704.5j): wrong, the others of its name are still counted with it.
    (!super::has(free, si) || gx_state::mutant::on("exempt-legend-still-counted"))
        .then(|| sba_cand::legend_key(f, v, si))
        .flatten()
}

/// Takes out of the gathered sets of `held` what a rule passes over. Returns whether any stays.
pub(super) fn filter<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    body: &mut [u8],
    sb: usize,
    held: u32,
) -> Result<bool, StepError> {
    cx.pull(ViewId::Chars)?;
    let walkers = held & LOYALTY != 0 && loyalty(cx, body, sb)?;
    Ok(held & !LOYALTY != 0 && legends(cx, body, sb)? || walkers)
}

/// Takes the planeswalkers that stay with loyalty 0 (CR 704.5i) out of the gathered set of that check.
fn loyalty<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    body: &mut [u8],
    sb: usize,
) -> Result<bool, StepError> {
    let at = SETS - H + obj::LOYALTY * sb;
    let set = body.get_mut(at..at + sb).ok_or(StepError::Derive)?;
    let mut was = [0u8; MAX_SET];
    if let Some(w) = was.get_mut(..sb) {
        w.copy_from_slice(set);
    }
    let hi = usize::from(cx.g.regions().header.slot_high);
    let (prog, v) = (cx.env.derive.prog, cx.d.view());
    let mut any = false;
    for si in bits(&was, hi) {
        let goes = !player_rules::names_object(prog, cx.g, &v, kind::KEEPS_AT_ZERO_LOYALTY, si);
        put_bit(set, si, goes);
        any |= goes;
    }
    Ok(any)
}

/// Takes out of the gathered set of the legend rule the permanents it doesn't apply to, and those
/// that are then alone of their name. Returns whether any stays.
fn legends<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    body: &mut [u8],
    sb: usize,
) -> Result<bool, StepError> {
    let free = set(cx);
    let at = SETS - H + obj::LEGEND * sb;
    let legends = body.get_mut(at..at + sb).ok_or(StepError::Derive)?;
    let mut was = [0u8; MAX_SET];
    if let Some(w) = was.get_mut(..sb) {
        w.copy_from_slice(legends);
    }
    let hi = usize::from(cx.g.regions().header.slot_high);
    let facts = cx.g.facts();
    let v = cx.d.view();
    let mut any = false;
    for si in bits(&was, hi) {
        let k = key(&free, &facts, &v, si);
        let stays = k.is_some_and(|k| {
            bits(&was, hi).any(|y| y != si && super::legend::in_group(key(&free, &facts, &v, y), k))
        });
        put_bit(legends, si, stays);
        any |= stays;
    }
    Ok(any)
}
