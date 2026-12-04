//! Layer 5 dependency provider (CR 613.8a, 613.1e): an entry `x` whose scope
//! filter reads colours depends on another layer-5 entry `y` of the same CDA
//! class when `y` writes colours and applying `y` to scratch copies of `y`'s
//! members changes `x`'s membership.
//!
//! A part filter (`types_any`, `ctl`, `other`) never reads colours; only a
//! static's program filter (`Program::part_filter`) can, so a layer-5 part
//! with no program filter is never a consumer.
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md) ("Dependency order").

use super::{Entry, MAX, trial};
use crate::ce::part::{Op, Part, Program, layer};
use crate::ce::{self, NO_RECORD};
use crate::chars::{Walk, colours};
use crate::derive::{self, DeriveError};
use gx_state::event::chars_field::{self as cf, FieldMask};
use gx_state::event::emit::ce_scope;
use gx_state::store::d06_layers::{CeEntry, ChEntry};

/// Layer-5 characteristics fields written by `op`.
pub(crate) const fn writes(op: Op) -> FieldMask {
    if matches!(op, Op::AddColors | Op::SetColors) {
        cf::CHARS_COLORS
    } else {
        0
    }
}

/// Layer-5 characteristics fields read by `e`'s scope filter.
pub(crate) fn reads(prog: &dyn Program, e: &CeEntry, p: &Part) -> FieldMask {
    if e.scope != ce_scope::NONE || (!p.filter.attached && (p.filter.self_only || p.cda)) {
        return 0;
    }
    if prog.has_part_filters()
        && e.record == NO_RECORD
        && let Some(pf) = prog.part_filter(e.routine, e.part)
    {
        return pf.chars_reads & cf::CHARS_COLORS;
    }
    0
}

/// Combined layer-5 writes of live parts in `y_mask` and reads of live parts in `x_mask`.
fn group_rw(w: &Walk<'_, '_>, buf: &[Entry], y_mask: u32, x_mask: u32) -> (FieldMask, FieldMask) {
    let mut yw = 0;
    let mut ym = y_mask;
    while ym != 0 {
        let yi = ym.trailing_zeros() as usize;
        ym &= ym - 1;
        if let Some(ey) = buf.get(yi)
            && let Some(py) = ey.part
            && w.live(&ey.ce)
        {
            yw |= writes(py.op);
        }
    }
    let mut xr = 0;
    let mut xm = x_mask;
    while xm != 0 {
        let xi = xm.trailing_zeros() as usize;
        xm &= xm - 1;
        if let Some(ex) = buf.get(xi)
            && let Some(px) = ex.part
            && w.live(&ex.ce)
        {
            xr |= reads(w.prog, &ex.ce, &px);
        }
    }
    (yw, xr)
}

/// Whether any live part in `x_mask` changes membership on slot `si` between
/// `before` and `after`.
fn membership_changed(
    w: &Walk<'_, '_>,
    buf: &[Entry],
    x_mask: u32,
    before: &ChEntry,
    after: &ChEntry,
    si: usize,
) -> bool {
    let mut xm = x_mask;
    while xm != 0 {
        let xi = xm.trailing_zeros() as usize;
        xm &= xm - 1;
        if let Some(ex) = buf.get(xi)
            && ex.part.is_some()
            && w.live(&ex.ce)
        {
            if trial::member_in(w, ex, before, si) != trial::member_in(w, ex, after, si) {
                return true;
            }
            if ex.ce.flags & ce::flag::MULTI != 0 {
                return false;
            }
        }
    }
    false
}

/// Whether layer-5 effect group `y_mask` is a provider of layer-5 effect group
/// `x_mask` (CR 613.8a, 613.1e): both layer 5, the same CDA class, distinct
/// effects, both live, `x` not already fixed in an earlier layer, `y` writes
/// colours, `x`'s scope filter reads colours, and trial-applying `y` as one
/// whole effect changes some member's colours and `x`'s membership of it.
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
    if y0.ce.layer != layer::L5
        || x0.ce.layer != layer::L5
        || (y0.ce.flags & ce::flag::CDA) != (x0.ce.flags & ce::flag::CDA)
        || y0.ce.effect == x0.ce.effect
    {
        return Ok(false);
    }
    // Once started with a fixed member set from an earlier layer (CR 613.6),
    // `x`'s membership cannot change in layer 5.
    if derive::has(w.started, x0.ce.effect as usize) && w.fixed_set(x0.ce.effect).is_some() {
        return Ok(false);
    }
    let (yw, xr) = group_rw(w, buf, y_mask, x_mask);
    if yw & xr == 0 {
        return Ok(false);
    }
    let mut copies = [trial::Copy::ZERO; MAX];
    let n = trial::applies_group(w, buf, y_mask, &mut copies)?;
    for c in copies.iter().take(n) {
        let si = usize::from(c.slot);
        let Some(before) = w.walk.get(si) else {
            continue;
        };
        if colours(&c.entry) != colours(before)
            && membership_changed(w, buf, x_mask, before, &c.entry, si)
        {
            return Ok(true);
        }
    }
    Ok(false)
}
