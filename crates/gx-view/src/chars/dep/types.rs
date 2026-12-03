//! Layer 4 dependency provider (CR 613.8a, 613.1d): a layer-4 entry `x`
//! whose scope reads card types or subtypes depends on another layer-4 entry
//! `y` of the same CDA class when `y` writes what `x` reads and applying `y`
//! to scratch copies of `y`'s members changes `x`'s membership.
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

/// Layer-4 characteristics fields written by `op`. `SetTypes` and
/// `RemoveTypes` also write subtypes because `subtype::retain_fitting` drops
/// subtypes that no longer fit the remaining card types (CR 205.1a, 205.3d).
pub(crate) const fn writes(op: Op) -> FieldMask {
    match op {
        Op::AddTypes => cf::CHARS_TYPES,
        Op::SetTypes | Op::RemoveTypes => cf::CHARS_TYPES | cf::CHARS_SUBTYPES,
        Op::AddSubtypes | Op::RemoveSubtypes | Op::SetSubtypes | Op::SetCreatureSubtypes => {
            cf::CHARS_SUBTYPES
        }
        _ => 0,
    }
}

/// Layer-4 characteristics fields read by `e`'s scope filter.
pub(crate) fn reads(prog: &dyn Program, e: &CeEntry, p: &Part) -> FieldMask {
    if e.scope != ce_scope::NONE || (!p.filter.attached && (p.filter.self_only || p.cda)) {
        return 0;
    }
    let mut mask = if p.filter.types_any != 0 {
        cf::CHARS_TYPES
    } else {
        0
    };
    if prog.has_part_filters()
        && e.record == NO_RECORD
        && let Some(pf) = prog.part_filter(e.routine, e.part)
    {
        mask |= pf.chars_reads & (cf::CHARS_TYPES | cf::CHARS_SUBTYPES);
    }
    mask
}

/// Whether layer-4 entry `y` is a provider of layer-4 entry `x` (CR 613.8a).
pub(super) fn provides(w: &Walk<'_, '_>, y: &Entry, x: &Entry) -> Result<bool, DeriveError> {
    let (Some(py), Some(px)) = (y.part, x.part) else {
        return Ok(false);
    };
    if y.ce.layer != layer::L4
        || x.ce.layer != layer::L4
        || (y.ce.flags & ce::flag::CDA) != (x.ce.flags & ce::flag::CDA)
        || !w.live(&y.ce)
        || !w.live(&x.ce)
    {
        return Ok(false);
    }
    // Once started with a fixed member set from an earlier layer (CR 613.6),
    // `x`'s membership cannot change in layer 4.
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
        if c.entry != *before
            && trial::member_in(w, x, before, si) != trial::member_in(w, x, &c.entry, si)
        {
            return Ok(true);
        }
    }
    Ok(false)
}
