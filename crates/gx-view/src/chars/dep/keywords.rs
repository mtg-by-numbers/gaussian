//! Layer 6 keyword-membership provider (CR 613.8a): an unstarted layer-6 entry
//! `x` whose scope filter reads keywords depends on another layer-6 entry `y`
//! of the same CDA class when `y` gives or takes keywords and applying `y` to
//! scratch copies of `y`'s members changes `x`'s membership.
//!
//! It mirrors the layer-7 provider ([`super::pt`]); the existence test for a
//! `RemoveAll` that strips `x`'s source lives in [`super::abilities`].
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md) ("Dependency order").

use super::{Entry, MAX, pt, trial};
use crate::ce::part::{Op, Part, Program, layer};
use crate::ce::{self, NO_RECORD};
use crate::chars::{self, Walk};
use crate::derive::{self, DeriveError};
use gx_state::event::chars_field::{self as cf, FieldMask};
use gx_state::event::emit::ce_scope;
use gx_state::store::d06_layers::CeEntry;

/// Whether `op` gives or takes keywords (layer 6).
pub(crate) const fn writes(op: Op) -> bool {
    matches!(op, Op::AddKeywords | Op::RemoveKeywords | Op::RemoveAll)
}

/// Characteristics fields `e`'s scope filter reads that layer 6 writes: only a
/// static's program filter (`Program::part_filter`) can read keywords.
pub(crate) fn reads(prog: &dyn Program, e: &CeEntry, p: &Part) -> FieldMask {
    if e.scope != ce_scope::NONE || (!p.filter.attached && (p.filter.self_only || p.cda)) {
        return 0;
    }
    if prog.has_part_filters()
        && e.record == NO_RECORD
        && let Some(pf) = prog.part_filter(e.routine, e.part)
    {
        return pf.chars_reads & cf::CHARS_ABILITIES;
    }
    0
}

/// Whether any live part in `y_mask` writes keywords and any live part in
/// `x_mask` reads them.
fn group_rw(w: &Walk<'_, '_>, buf: &[Entry], y_mask: u32, x_mask: u32) -> bool {
    let live = |i: usize| buf.get(i).filter(|e| e.part.is_some() && w.live(&e.ce));
    let mut ym = y_mask;
    let mut writes_kw = false;
    while ym != 0 {
        let yi = ym.trailing_zeros() as usize;
        ym &= ym - 1;
        if let Some(ey) = live(yi)
            && ey.part.is_some_and(|p| writes(p.op))
        {
            writes_kw = true;
            break;
        }
    }
    if !writes_kw {
        return false;
    }
    let mut xm = x_mask;
    while xm != 0 {
        let xi = xm.trailing_zeros() as usize;
        xm &= xm - 1;
        if let Some(ex) = live(xi)
            && let Some(px) = ex.part
            && reads(w.prog, &ex.ce, &px) != 0
        {
            return true;
        }
    }
    false
}

/// Whether layer-6 effect group `y_mask` is a provider of layer-6 effect group
/// `x_mask` (CR 613.8a): same CDA class, distinct effects, both live, `x` not
/// already fixed in an earlier layer (CR 613.6), `y` gives or takes keywords,
/// `x`'s scope reads them, and trial-applying `y` as one whole effect changes
/// `x`'s membership over some member of `y`.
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
    if derive::has(w.started, x0.ce.effect as usize) && w.fixed_set(x0.ce.effect).is_some() {
        return Ok(false);
    }
    if !group_rw(w, buf, y_mask, x_mask) {
        return Ok(false);
    }
    let mut copies = [trial::Copy::ZERO; MAX];
    let n = trial::applies_group(w, buf, y_mask, &mut copies)?;
    for c in copies.iter().take(n) {
        let si = usize::from(c.slot);
        let Some(before) = w.walk.get(si) else {
            continue;
        };
        if chars::keywords(&c.entry) != chars::keywords(before)
            && pt::membership_changed(w, buf, x_mask, before, &c.entry, si)
        {
            return Ok(true);
        }
    }
    Ok(false)
}
