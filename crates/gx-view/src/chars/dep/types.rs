//! Layer 4 dependency provider (CR 613.8a, 613.1d): a layer-4 entry `x`
//! depends on another layer-4 entry `y` of the same CDA class when `y` writes
//! what `x` reads and applying `y` to scratch copies of `y`'s members either
//! changes `x`'s membership or changes what a card-type-gated subtype op
//! (`AddSubtypes`, `SetSubtypes`, `SetCreatureSubtypes`) does to a shared
//! member (CR 205.3d, 205.3m).
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md) ("Dependency order").

use super::{Entry, MAX, trial};
use crate::ce::part::{Op, Part, Program, layer};
use crate::ce::{self, NO_RECORD};
use crate::chars::{Walk, ch_flag, subtype};
use crate::derive::{self, DeriveError};
use gx_prog::filter::{SUBTYPE_CELLS, Subtypes};
use gx_state::event::chars_field::{self as cf, FieldMask};
use gx_state::event::emit::ce_scope;
use gx_state::store::d06_layers::{CeEntry, ChEntry};

/// Whether a layer-4 subtype op's output is gated by the target's current
/// card types (CR 205.3d, 205.3m, 613.8a).
const fn subtype_output_reads_types(op: Op) -> bool {
    matches!(
        op,
        Op::AddSubtypes | Op::SetSubtypes | Op::SetCreatureSubtypes
    )
}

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

/// Layer-4 characteristics fields read by `e`'s scope filter or subtype output.
pub(crate) fn reads(prog: &dyn Program, e: &CeEntry, p: &Part) -> FieldMask {
    let mut mask = if subtype_output_reads_types(p.op) {
        cf::CHARS_TYPES
    } else {
        0
    };
    if e.scope == ce_scope::NONE && (p.filter.attached || (!p.filter.self_only && !p.cda)) {
        if p.filter.types_any != 0 {
            mask |= cf::CHARS_TYPES;
        }
        if prog.has_part_filters()
            && e.record == NO_RECORD
            && let Some(pf) = prog.part_filter(e.routine, e.part)
        {
            mask |= pf.chars_reads & (cf::CHARS_TYPES | cf::CHARS_SUBTYPES);
        }
    }
    mask
}

/// Canonical sorted set of non-zero subtype ids present in `to` but not `from`.
fn subtype_diff(from: Subtypes, to: Subtypes) -> Subtypes {
    let mut diff = [0u16; SUBTYPE_CELLS];
    let mut k = 0;
    for id in to {
        if id != 0
            && !from.contains(&id)
            && !diff.contains(&id)
            && let Some(slot) = diff.get_mut(k)
        {
            *slot = id;
            k += 1;
        }
    }
    diff.sort_unstable();
    diff
}

/// Exact added/removed subtype and `ALL_CREATURE_TYPES` delta from `orig` to `out`.
fn subtype_delta(
    prog: &dyn Program,
    orig: &ChEntry,
    out: &ChEntry,
) -> (Subtypes, Subtypes, u8, u8) {
    let a = subtype::of(prog, orig);
    let b = subtype::of(prog, out);
    (
        subtype_diff(a, b),
        subtype_diff(b, a),
        (out.flags & !orig.flags) & ch_flag::ALL_CREATURE_TYPES,
        (orig.flags & !out.flags) & ch_flag::ALL_CREATURE_TYPES,
    )
}

/// Whether trial-applying `x` produces a different subtype delta on `after` than
/// on `before` (CR 613.8a "what it does to any of the things it applies to").
fn output_differs(
    w: &Walk<'_, '_>,
    x: &Entry,
    before: &ChEntry,
    after: &ChEntry,
) -> Result<bool, DeriveError> {
    let a = trial::apply_slot(w, x, before)?;
    let b = trial::apply_slot(w, x, after)?;
    Ok(subtype_delta(w.prog, before, &a) != subtype_delta(w.prog, after, &b))
}

/// Whether layer-4 entry `y` is a provider of layer-4 entry `x` (CR 613.8a).
pub(super) fn provides(w: &Walk<'_, '_>, y: &Entry, x: &Entry) -> Result<bool, DeriveError> {
    let (Some(py), Some(px)) = (y.part, x.part) else {
        return Ok(false);
    };
    if y.ce.layer != layer::L4
        || x.ce.layer != layer::L4
        || y.ce.effect == x.ce.effect
        || (y.ce.flags & ce::flag::CDA) != (x.ce.flags & ce::flag::CDA)
        || !w.live(&y.ce)
        || !w.live(&x.ce)
    {
        return Ok(false);
    }
    // Once started with a fixed member set from an earlier layer (CR 613.6),
    // `x`'s membership cannot change in layer 4, though a card-type change can
    // still alter what a subtype op does to a shared member (CR 613.8a).
    let fixed = derive::has(w.started, x.ce.effect as usize) && w.fixed_set(x.ce.effect).is_some();
    let output_check = subtype_output_reads_types(px.op) && writes(py.op) & cf::CHARS_TYPES != 0;
    if fixed && !output_check {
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
        if c.entry == *before {
            continue;
        }
        let was = trial::member_in(w, x, before, si);
        let now = trial::member_in(w, x, &c.entry, si);
        if (!fixed && was != now)
            || (output_check && was && now && output_differs(w, x, before, &c.entry)?)
        {
            return Ok(true);
        }
    }
    Ok(false)
}
