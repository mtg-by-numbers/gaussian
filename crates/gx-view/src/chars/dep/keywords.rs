//! Layer 6 keyword-membership provider (CR 613.8a): an unstarted layer-6 entry
//! `x` whose scope filter reads keywords depends on another layer-6 entry `y`
//! of the same CDA class when `y` gives or takes keywords and applying `y` to
//! scratch copies of `y`'s members changes `x`'s membership.
//!
//! It mirrors the layer-7 provider ([`super::pt`]); the existence test for a
//! `RemoveAll` that strips `x`'s source lives in [`super::abilities`].
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md) ("Dependency order").

use super::{Entry, pt, trial};
use crate::ce::part::{Op, Part, Program, layer};
use crate::ce::{self, NO_RECORD};
use crate::chars::{self, Walk, kw, sig};
use crate::derive::{self, DeriveError};
use gx_state::event::chars_field as cf;
use gx_state::event::emit::ce_scope;
use gx_state::store::d06_layers::CeEntry;

/// The signature's keyword bits.
const BITS: u64 = (1 << 48) - 1;

/// The keyword bits part `p` may give or take (layer 6): none for another op.
/// A loss of hexproof takes every "hexproof from [quality]" too (CR 702.11e).
pub(crate) const fn writes(p: &Part) -> u64 {
    match p.op {
        Op::AddKeywords | Op::GrantKeywordsOf => p.arg & BITS,
        Op::RemoveKeywords if p.arg & kw::HEXPROOF != 0 => p.arg & BITS | kw::HEXPROOF_FROM,
        Op::RemoveKeywords => p.arg & BITS,
        Op::RemoveAll => BITS,
        _ => 0,
    }
}

/// The keyword bits `e`'s scope filter or `GrantKeywordsOf` part reads (CR 613.8a).
pub(crate) fn reads(prog: &dyn Program, e: &CeEntry, p: &Part) -> u64 {
    if p.op == Op::GrantKeywordsOf {
        return p.arg & BITS;
    }
    if e.scope != ce_scope::NONE || (!p.filter.attached && (p.filter.self_only || p.cda)) {
        return 0;
    }
    if prog.has_part_filters()
        && e.record == NO_RECORD
        && let Some(pf) = prog.part_filter(e.routine, e.part)
        && pf.chars_reads & cf::CHARS_ABILITIES != 0
    {
        return pf
            .clauses
            .iter()
            .take(usize::from(pf.n))
            .fold(0, |m, c| m | (c.mask >> sig::KEYWORDS) as u64 & BITS);
    }
    0
}

/// Whether some live part in `y_mask` writes a keyword that some live part in
/// `x_mask` reads: an effect that gives another keyword changes no membership
/// (CR 613.8a).
fn group_rw(w: &Walk<'_, '_>, buf: &[Entry], y_mask: u32, x_mask: u32) -> bool {
    let live = |i: usize| buf.get(i).filter(|e| e.part.is_some() && w.live(&e.ce));
    let mut ym = y_mask;
    let mut written = 0;
    while ym != 0 {
        let yi = ym.trailing_zeros() as usize;
        ym &= ym - 1;
        if let Some(py) = live(yi).and_then(|e| e.part) {
            written |= writes(&py);
        }
    }
    if written == 0 {
        return false;
    }
    let mut xm = x_mask;
    while xm != 0 {
        let xi = xm.trailing_zeros() as usize;
        xm &= xm - 1;
        if let Some(ex) = live(xi)
            && let Some(px) = ex.part
            && reads(w.prog, &ex.ce, &px) & written != 0
        {
            return true;
        }
    }
    false
}

/// Whether changing slot `si` from `before` to `after` changes what some live `GrantKeywordsOf`
/// part in `x_mask` grants (CR 613.8a).
fn keywords_of_changed(
    w: &Walk<'_, '_>,
    buf: &[Entry],
    x_mask: u32,
    before: &gx_state::store::d06_layers::ChEntry,
    after: &gx_state::store::d06_layers::ChEntry,
    si: usize,
) -> bool {
    // Engine point (CR 613.8a, wrong): `GrantKeywordsOf` ignores layer-6 dependencies on the objects it reads.
    if gx_state::mutant::on("keywords-of-dep-ignored") {
        return false;
    }
    let mut xm = x_mask;
    while xm != 0 {
        let xi = xm.trailing_zeros() as usize;
        xm &= xm - 1;
        let Some(ex) = buf.get(xi).filter(|e| w.live(&e.ce)) else {
            continue;
        };
        let Some(px) = ex.part.filter(|p| p.op == Op::GrantKeywordsOf) else {
            continue;
        };
        let ctl = chars::effect_controller(w.f, w.walk, &ex.ce);
        if !w.keywords_of_reads(&px, ctl, ex.ce.src, si) {
            continue;
        }
        if px.arg & gx_prog::keyword_set::BATTLEFIELD_OPP != 0 {
            let list = px.arg & BITS;
            let kw_diff = (chars::keywords(before) ^ chars::keywords(after)) & list != 0;
            let pmask = if px.arg & gx_prog::keyword_set::PROT_COLOUR_ONLY != 0 {
                0x1F
            } else {
                0x3F
            };
            let prot_diff = list & kw::PROTECTION != 0
                && (chars::protection(before) ^ chars::protection(after)) & pmask != 0;
            if kw_diff || prot_diff {
                return true;
            }
        } else if (before.flags ^ after.flags) & chars::ch_flag::LOST_ALL != 0 {
            return true;
        }
    }
    false
}

/// Whether layer-6 effect group `y_mask` is a provider of layer-6 effect group
/// `x_mask` (CR 613.8a): same CDA class, distinct effects, both live, `x` not
/// already fixed in an earlier layer (CR 613.6), `y` gives or takes keywords,
/// `x`'s scope or `GrantKeywordsOf` reads them, and trial-applying `y` as one
/// whole effect changes `x`'s membership or granted keywords over some member of `y`.
pub(super) fn provides(
    w: &Walk<'_, '_>,
    buf: &[Entry],
    y_mask: u32,
    x_mask: u32,
) -> Result<bool, DeriveError> {
    if y_mask == 0 || x_mask == 0 {
        return Ok(false);
    }
    let (Some(y0), Some(x0)) = (
        buf.get(y_mask.trailing_zeros() as usize),
        buf.get(x_mask.trailing_zeros() as usize),
    ) else {
        return Ok(false);
    };
    if y0.ce.layer != layer::L6
        || x0.ce.layer != layer::L6
        || (y0.ce.flags & ce::flag::CDA) != (x0.ce.flags & ce::flag::CDA)
        || y0.ce.effect == x0.ce.effect
    {
        return Ok(false);
    }
    if w.fixed(&x0.ce).is_some() {
        return Ok(false);
    }
    if !group_rw(w, buf, y_mask, x_mask) {
        return Ok(false);
    }
    trial::any_copy(w, buf, y_mask, |c| {
        let si = usize::from(c.slot);
        w.walk.get(si).is_some_and(|before| {
            let changed = chars::keywords(&c.entry) != chars::keywords(before)
                || (c.entry.flags ^ before.flags) & chars::ch_flag::LOST_ALL != 0
                || chars::protection(&c.entry) != chars::protection(before);
            changed
                && (pt::membership_changed(w, buf, x_mask, before, &c.entry, si)
                    || keywords_of_changed(w, buf, x_mask, before, &c.entry, si))
        })
    })
}

/// Whether layer-6 effect group `group` waits on an unapplied keyword counter
/// (stamp `>= from`) on some object in R (CR 122.1b, 613.7c, 613.8a): `group`
/// is not already fixed in an earlier layer (CR 613.6), some live part's scope
/// reads that counter's keyword, and adding that keyword to the object changes
/// `group`'s scope answer for it.
pub(super) fn waits_on_counter(w: &Walk<'_, '_>, group: &[Entry], from: u64) -> bool {
    let Some(x0) = group.first() else {
        return false;
    };
    if x0.ce.layer != layer::L6 {
        return false;
    }
    if w.fixed(&x0.ce).is_some() {
        return false;
    }
    let mut read_kw = 0u64;
    for ex in group {
        if let Some(px) = ex.part
            && w.live(&ex.ce)
        {
            read_kw |= reads(w.prog, &ex.ce, &px);
        }
    }
    if read_kw == 0 {
        return false;
    }
    let x_mask = u32::MAX
        .checked_shr((super::MAX.saturating_sub(group.len())) as u32)
        .unwrap_or(0);
    let pool = w.f.counter_spill;
    for si in derive::members(w.sets.get(..w.words).unwrap_or(&[])) {
        let (Some(slot), Some(before)) = (w.f.slots.get(si), w.walk.get(si)) else {
            continue;
        };
        let before_kw = chars::keywords(before);
        let mut any = false;
        let mut waited = false;
        crate::chars::keyword::slot_counters(pool, slot.spill, &mut any, |stamp, bit| {
            if !waited && u64::from(stamp) >= from && bit & read_kw != 0 && before_kw & bit == 0 {
                let after = chars::with_keywords(before, before_kw | bit);
                if pt::membership_changed(w, group, x_mask, before, &after, si)
                    || keywords_of_changed(w, group, x_mask, before, &after, si)
                {
                    waited = true;
                }
            }
        });
        if waited {
            return true;
        }
    }
    false
}
