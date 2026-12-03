//! Layer 7 dependency provider (CR 613.8a, 613.4): within one sublayer
//! (`L7A..=L7D`), an entry `x` whose scope filter reads power or toughness
//! depends on another entry `y` of the same sublayer and CDA class when `y`
//! writes power or toughness and applying `y` to scratch copies of `y`'s
//! members changes `x`'s membership.
//!
//! `Op::ModPtCount` counts objects by card types (fixed by layer 4), so it is
//! a producer of power/toughness here and never a consumer unless its own
//! scope carries a P/T-reading program filter.
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md) ("Dependency order").

use super::{Entry, MAX, trial};
use crate::ce::part::{Op, Part, Program, layer};
use crate::ce::{self, NO_RECORD};
use crate::chars::Walk;
use crate::derive::{self, DeriveError};
use gx_state::event::chars_field::{self as cf, FieldMask};
use gx_state::event::emit::ce_scope;
use gx_state::store::d06_layers::CeEntry;

/// Layer-7 characteristics fields written by `op`.
pub(crate) const fn writes(op: Op) -> FieldMask {
    if op.is_pt_op() { cf::CHARS_PT } else { 0 }
}

/// Layer-7 characteristics fields read by `e`'s scope filter. A part filter
/// (`types_any`, `ctl`, `other`) never reads power or toughness; only a
/// static's program filter (`Program::part_filter`) can.
pub(crate) fn reads(prog: &dyn Program, e: &CeEntry, p: &Part) -> FieldMask {
    if e.scope != ce_scope::NONE || (!p.filter.attached && (p.filter.self_only || p.cda)) {
        return 0;
    }
    if prog.has_part_filters()
        && e.record == NO_RECORD
        && let Some(pf) = prog.part_filter(e.routine, e.part)
    {
        return pf.chars_reads & cf::CHARS_PT;
    }
    0
}

/// Whether layer-7 entry `y` is a provider of layer-7 entry `x` (CR 613.8a,
/// 613.4): same sublayer in `L7A..=L7D`, same CDA class, both live, `x` not
/// already fixed in an earlier layer, `y` writes P/T, `x`'s scope reads P/T,
/// and trial-applying `y` changes `x`'s membership over some member of `y`.
/// Two parts of one effect (one `effect` id) never depend on each other: a
/// multi-part effect fixes its member set once, before its first part applies
/// (CR 613.6, 613.7).
pub(super) fn provides(w: &Walk<'_, '_>, y: &Entry, x: &Entry) -> Result<bool, DeriveError> {
    let (Some(py), Some(px)) = (y.part, x.part) else {
        return Ok(false);
    };
    if y.ce.layer != x.ce.layer
        || !(layer::L7A..=layer::L7D).contains(&y.ce.layer)
        || (y.ce.flags & ce::flag::CDA) != (x.ce.flags & ce::flag::CDA)
        || y.ce.effect == x.ce.effect
        || !w.live(&y.ce)
        || !w.live(&x.ce)
    {
        return Ok(false);
    }
    // Once started with a fixed member set from an earlier layer (CR 613.6),
    // `x`'s membership cannot change in layer 7.
    if derive::has(w.started, x.ce.effect as usize) && w.fixed_set(x.ce.effect).is_some() {
        return Ok(false);
    }
    if writes(py.op) & reads(w.prog, &x.ce, &px) == 0 {
        return Ok(false);
    }
    let mut copies = [trial::Copy::ZERO; MAX];
    let n = trial::applies(w, y, &mut copies)?;
    for c in copies.iter().take(n) {
        let si = usize::from(c.slot);
        let Some(before) = w.walk.get(si) else {
            continue;
        };
        if (c.entry.power != before.power || c.entry.toughness != before.toughness)
            && trial::member_in(w, x, before, si) != trial::member_in(w, x, &c.entry, si)
        {
            return Ok(true);
        }
    }
    Ok(false)
}
