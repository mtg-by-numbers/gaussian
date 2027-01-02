//! Layer 4 dependency provider (CR 613.8a, 613.1d): a layer-4 entry `x`
//! depends on another layer-4 entry `y` of the same CDA class when `y` writes
//! what `x` reads and applying `y` to scratch copies of `y`'s members either
//! changes `x`'s membership or changes what a card-type-gated subtype op
//! (`AddSubtypes`, `SetSubtypes`, `SetCreatureSubtypes`) does to a shared
//! member (CR 205.3d, 205.3m).
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md) ("Dependency order").

use super::{Entry, MAX, trial};
use crate::ce::part::{Op, Part, Program, layer, static_cond};
use crate::ce::{self, NO_RECORD};
use crate::chars::{Walk, ch_flag, subtype, types};
use crate::derive::{self, DeriveError};
use gx_prog::filter::{ALL_CREATURE_TYPES, OBJECT_SUBTYPE_CELLS};
use gx_prog::subtype_kinds::ty;
use gx_state::event::chars_field::{self as cf, FieldMask};
use gx_state::event::emit::ce_scope;
use gx_state::store::d06_layers::{CeEntry, ChEntry};

/// Stack buffer wide enough for `OBJECT_SUBTYPE_CELLS` existing subtypes plus at most
/// 4 ids carried by one `Part::arg`, so speculative subtype-delta probing never
/// hits the entry's cell limit.
const WIDE: usize = OBJECT_SUBTYPE_CELLS + 4;
type WideSubtypes = [u16; WIDE];

/// Whether a layer-4 subtype op's output is gated by the target's current
/// card types (CR 205.3d, 205.3m, 613.8a).
const fn subtype_output_reads_types(op: Op) -> bool {
    matches!(
        op,
        Op::AddSubtypes | Op::SetSubtypes | Op::SetCreatureSubtypes | Op::ClearLandSubtypes
    )
}

/// Layer-4 characteristics fields written by `op`. `SetTypes` and
/// `RemoveTypes` also write subtypes because `subtype::retain_fitting` drops
/// subtypes that no longer fit the remaining card types (CR 205.1a, 205.3d).
pub(crate) const fn writes(op: Op) -> FieldMask {
    match op {
        Op::AddTypes => cf::CHARS_TYPES,
        Op::SetTypes | Op::RemoveTypes => cf::CHARS_TYPES | cf::CHARS_SUBTYPES,
        Op::AddSubtypes
        | Op::RemoveSubtypes
        | Op::SetSubtypes
        | Op::SetCreatureSubtypes
        | Op::ClearLandSubtypes => cf::CHARS_SUBTYPES,
        _ => 0,
    }
}

/// Layer-4 characteristics fields read by `e`'s scope filter or subtype output.
pub(crate) fn reads(prog: &dyn Program, e: &CeEntry, p: &Part) -> FieldMask {
    let mut mask =
        if subtype_output_reads_types(p.op) || e.reserve as u8 == static_cond::CONTROLS_AT_LEAST {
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

/// Whether the `CONTROLS_AT_LEAST` count of entry `e` can move in layer 4. One with a filter beside a
/// part of this layer asks for names and controllers alone (`gx-compile::statics::gate`), which are
/// final before it (CR 613.1), so no effect here changes whether `e` exists (CR 613.8a).
fn counts_types(w: &Walk<'_, '_>, e: &CeEntry) -> bool {
    let slot = w.f.slots.get(usize::from(e.src as u16));
    slot.is_none_or(|s| ce::cond::entry_filter(w.f, w.prog, s, e).is_none())
}

/// Canonical sorted set of non-zero subtype ids present in `to` but not `from`.
fn wide_diff(from: &[u16], to: &[u16]) -> WideSubtypes {
    let mut diff = [0u16; WIDE];
    let mut k = 0;
    for &id in to {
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

/// Mirrors `subtype::clear_for_set` on a `WideSubtypes` scratch buffer.
fn clear_wide_for_set(
    prog: &dyn Program,
    cur: &mut WideSubtypes,
    all_out: &mut bool,
    ids: [u16; 4],
    all: bool,
    t: u16,
) {
    let set_kinds: u16 = if all {
        ty::CREATURE | ty::KINDRED
    } else {
        ids.into_iter()
            .filter(|&i| i != 0)
            .fold(0u16, |acc, id| acc | prog.subtype_types(id))
    };
    if set_kinds == 0 {
        *cur = [0; WIDE];
        *all_out = false;
        return;
    }
    let replace_kinds = set_kinds & t;
    for c in cur.iter_mut() {
        if *c != 0 && prog.subtype_types(*c) & replace_kinds != 0 {
            *c = 0;
        }
    }
    if replace_kinds & (ty::CREATURE | ty::KINDRED) != 0 {
        *all_out = false;
    }
}

/// Clears land subtypes from `cur` without disturbing other subtype kinds (CR 205.3i, 305.7).
fn clear_wide_land(prog: &dyn Program, cur: &mut WideSubtypes) {
    for id in cur.iter_mut() {
        if *id != 0 && prog.subtype_types(*id) & ty::LAND != 0 {
            *id = 0;
        }
    }
}

fn apply_wide_op(
    prog: &dyn Program,
    cur: &mut WideSubtypes,
    all_out: &mut bool,
    p: &Part,
    ids: [u16; 4],
    t: u16,
) {
    let can_all = t & (ty::CREATURE | ty::KINDRED) != 0;
    let all = p.arg == ALL_CREATURE_TYPES;
    match p.op {
        Op::SetSubtypes => {
            clear_wide_for_set(prog, cur, all_out, ids, all, t);
            if all && can_all {
                *all_out = true;
            }
        }
        Op::SetCreatureSubtypes if can_all => {
            for id in cur
                .iter_mut()
                .filter(|id| subtype::creature_type(prog, **id))
            {
                *id = 0;
            }
            *all_out = all;
        }
        Op::ClearLandSubtypes if t & ty::LAND != 0 => clear_wide_land(prog, cur),
        Op::AddSubtypes if all && can_all => *all_out = true,
        Op::RemoveSubtypes if all => *all_out = false,
        _ => {}
    }
}

/// Mirrors `subtype::apply` on a `WideSubtypes` buffer without overflowing the
/// 4-cell inline limit during speculative dependency probing.
fn apply_wide_subtype(
    prog: &dyn Program,
    cur: &mut WideSubtypes,
    all_out: &mut bool,
    p: &Part,
    t: u16,
) {
    let ids = if p.arg == ALL_CREATURE_TYPES {
        [0; 4]
    } else {
        [
            p.arg as u16,
            (p.arg >> 16) as u16,
            (p.arg >> 32) as u16,
            (p.arg >> 48) as u16,
        ]
    };
    apply_wide_op(prog, cur, all_out, p, ids, t);
    if p.op == Op::RemoveSubtypes {
        for c in cur.iter_mut() {
            if *c != 0 && ids.contains(c) {
                *c = 0;
            }
        }
    } else {
        for id in ids.into_iter().filter(|&i| i != 0) {
            if cur.contains(&id) {
                continue;
            }
            let kind = prog.subtype_types(id);
            if kind != 0 && kind & t == 0 {
                continue;
            }
            if let Some(free) = cur.iter_mut().find(|c| **c == 0) {
                *free = id;
            }
        }
    }
}

/// A slot's subtype set and "every creature type" flag as the parts of one
/// effect group have left them (CR 613.8a: a later part works on what the
/// earlier parts produced).
#[derive(Clone, Copy)]
struct SubState {
    cur: WideSubtypes,
    all: bool,
}

impl SubState {
    fn of(prog: &dyn Program, orig: &ChEntry) -> Self {
        let mut cur = [0u16; WIDE];
        for (dst, src) in cur.iter_mut().zip(subtype::of(prog, orig)) {
            *dst = src;
        }
        Self {
            cur,
            all: orig.flags & ch_flag::ALL_CREATURE_TYPES != 0,
        }
    }

    /// Steps the state over part `p` applied at card-type mask `t` (the mask
    /// before the part): subtype ops through `apply_wide_subtype`, type ops
    /// through the `subtype::retain_fitting` drop (CR 205.1a, 205.3d).
    fn step(&mut self, prog: &dyn Program, p: &Part, t: u16) {
        if subtype_output_reads_types(p.op) || p.op == Op::RemoveSubtypes {
            apply_wide_subtype(prog, &mut self.cur, &mut self.all, p, t);
        } else if matches!(p.op, Op::SetTypes | Op::RemoveTypes) {
            let t = step_types(p.op, p.arg, t);
            if t & (ty::CREATURE | ty::KINDRED) == 0 {
                self.all = false;
            }
            for c in self.cur.iter_mut().filter(|c| **c != 0) {
                let kind = prog.subtype_types(*c);
                if kind != 0 && kind & t == 0 {
                    *c = 0;
                }
            }
        }
    }
}

/// Exact added/removed subtype and `ALL_CREATURE_TYPES` delta of applying
/// subtype part `p` to `base` at card-type mask `t`.
fn subtype_delta_for(
    prog: &dyn Program,
    base: &SubState,
    p: &Part,
    t: u16,
) -> (WideSubtypes, WideSubtypes, bool, bool) {
    let mut st = *base;
    apply_wide_subtype(prog, &mut st.cur, &mut st.all, p, t);
    (
        wide_diff(&base.cur, &st.cur),
        wide_diff(&st.cur, &base.cur),
        st.all && !base.all,
        base.all && !st.all,
    )
}

/// Whether trying the other effect changes what subtype part `p` does
/// (CR 613.8a "what it does to any of the things it applies to"): both card
/// type masks are tried on each starting subtype state, so only the card
/// types may make the difference (a creature type cannot be added to an
/// object that is no creature, CR 205.3d). A part that finds its work already
/// done, like a second making of the same effect, still adds the same types
/// to the same object: its starting subtypes are not part of the answer.
fn output_differs(
    prog: &dyn Program,
    p: &Part,
    before: (&SubState, u16),
    after: (&SubState, u16),
) -> bool {
    if gx_state::mutant::on("dependency-compares-own-subtypes") {
        return subtype_delta_for(prog, before.0, p, before.1)
            != subtype_delta_for(prog, after.0, p, after.1);
    }
    subtype_delta_for(prog, before.0, p, before.1) != subtype_delta_for(prog, before.0, p, after.1)
        || subtype_delta_for(prog, after.0, p, before.1)
            != subtype_delta_for(prog, after.0, p, after.1)
}

fn step_types(op: Op, arg: u64, t: u16) -> u16 {
    match op {
        Op::AddTypes => t | arg as u16,
        Op::SetTypes => arg as u16,
        Op::RemoveTypes => t & !(arg as u16),
        _ => t,
    }
}

/// Combined layer-4 writes of live parts in `y_mask`, reads of live parts in
/// `x_mask`, and whether any live part in `x_mask` has card-type-gated subtype
/// output.
fn group_rw(
    w: &Walk<'_, '_>,
    buf: &[Entry],
    y_mask: u32,
    x_mask: u32,
) -> (FieldMask, FieldMask, bool) {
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
    let mut sub_out = false;
    let mut xm = x_mask;
    while xm != 0 {
        let xi = xm.trailing_zeros() as usize;
        xm &= xm - 1;
        if let Some(ex) = buf.get(xi)
            && let Some(px) = ex.part
            && w.present(&ex.ce)
        {
            xr |= reads(w.prog, &ex.ce, &px);
            sub_out |= subtype_output_reads_types(px.op);
        }
    }
    (yw, xr, sub_out)
}

/// Whether an effect of the layer-4 parts `parts` depends on a change of one object from `before` to
/// `after` (CR 613.8a): what it applies to differs, unless that is `fixed` (CR 613.6), or what it does
/// to the object. Each part comes with whether it applies to the object before and after.
pub fn depends(
    prog: &dyn Program,
    (before, after): (&ChEntry, &ChEntry),
    (fixed, output_check): (bool, bool),
    parts: impl Iterator<Item = (Part, (bool, bool))>,
) -> bool {
    let mut t_before = types(before);
    let mut t_after = types(after);
    let mut sub_before = SubState::of(prog, before);
    let mut sub_after = SubState::of(prog, after);
    for (px, (was, now)) in parts {
        if (!fixed && was != now)
            || (output_check
                && subtype_output_reads_types(px.op)
                && was
                && now
                && output_differs(prog, &px, (&sub_before, t_before), (&sub_after, t_after)))
        {
            return true;
        }
        // CR 613.8a: only a side the part applies to is changed by it.
        if was {
            sub_before.step(prog, &px, t_before);
            t_before = step_types(px.op, px.arg, t_before);
        }
        if now {
            sub_after.step(prog, &px, t_after);
            t_after = step_types(px.op, px.arg, t_after);
        }
    }
    false
}

/// [`depends`] for effect group `x_mask` and a change to slot `si`, as the walk stands.
fn slot_depends(
    w: &Walk<'_, '_>,
    buf: &[Entry],
    x_mask: u32,
    flags: (bool, bool),
    pair: (&ChEntry, &ChEntry),
    si: usize,
) -> bool {
    let mut multi_mem: Option<(bool, bool)> = None;
    let mut xm = x_mask;
    let set_bits = core::iter::from_fn(|| {
        let xi = xm.trailing_zeros() as usize;
        xm &= xm.checked_sub(1)?;
        Some(xi)
    });
    let parts = set_bits.filter_map(|xi| {
        let ex = buf.get(xi)?;
        let px = ex.part.filter(|_| w.present(&ex.ce))?;
        let member = multi_mem.unwrap_or_else(|| {
            (
                trial::member_in(w, ex, pair.0, si),
                trial::member_in(w, ex, pair.1, si),
            )
        });
        if ex.ce.flags & ce::flag::MULTI != 0 {
            multi_mem = Some(member);
        }
        Some((px, member))
    });
    depends(w.prog, pair, flags, parts)
}

/// Whether layer-4 effect group `y_mask` removes the abilities of static `x0`'s
/// source slot via CR 305.7 basic-land-type replacement (CR 613.8a: `y` changes
/// the existence of `x0`).
fn strips_source(
    w: &Walk<'_, '_>,
    buf: &[Entry],
    y_mask: u32,
    x0: &Entry,
) -> Result<bool, DeriveError> {
    if x0.ce.record != NO_RECORD
        || derive::has(w.started, x0.ce.effect as usize)
        || !w.present(&x0.ce)
    {
        return Ok(false);
    }
    let has_basic_set = {
        let mut ym = y_mask;
        let mut hit = false;
        while ym != 0 {
            let yi = ym.trailing_zeros() as usize;
            ym &= ym - 1;
            if let Some(ey) = buf.get(yi)
                && let Some(py) = ey.part
                && w.live(&ey.ce)
                && subtype::is_basic_land_set(w.prog, &py)
            {
                hit = true;
                break;
            }
        }
        hit
    };
    if !has_basic_set {
        return Ok(false);
    }
    let src = x0.ce.src as u16 as usize;
    let Some(before) = w.walk.get(src) else {
        return Ok(false);
    };
    if before.flags & ch_flag::LOST_ALL != 0 {
        return Ok(false);
    }
    let mut one = [trial::Copy::ZERO; MAX];
    let n = trial::applies_group_in(w, buf, y_mask, (src, src + 1), &mut one)?;
    Ok(n > 0 && one[0].entry.flags & ch_flag::LOST_ALL != 0)
}

/// Whether layer-4 effect group `y_mask` is a provider of layer-4 effect group
/// `x_mask` (CR 613.8a).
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
    if y0.ce.layer != layer::L4
        || x0.ce.layer != layer::L4
        || y0.ce.effect == x0.ce.effect
        || (y0.ce.flags & ce::flag::CDA) != (x0.ce.flags & ce::flag::CDA)
    {
        return Ok(false);
    }
    if strips_source(w, buf, y_mask, x0)? {
        return Ok(true);
    }
    // Once started with a fixed member set from an earlier layer (CR 613.6),
    // `x`'s membership cannot change in layer 4, though a card-type change can
    // still alter what a subtype op does to a shared member (CR 613.8a).
    let fixed = w.fixed(&x0.ce).is_some();
    let (yw, xr, sub_out) = group_rw(w, buf, y_mask, x_mask);
    let output_check = sub_out && yw & cf::CHARS_TYPES != 0;
    // CR 613.8a: a conditional entry's existence depends on a layer-4 type
    // change that flips its count. Its condition reads card types, which are
    // final after layer 4, so the trial "as if `y` applied" decides it.
    let mut cond_x = 0u32;
    let mut xm = x_mask;
    while xm != 0 {
        let xi = xm.trailing_zeros() as usize;
        xm &= xm - 1;
        if let Some(ex) = buf.get(xi)
            && w.present(&ex.ce)
            && !derive::has(w.started, ex.ce.effect as usize)
            && ex.ce.reserve as u8 == static_cond::CONTROLS_AT_LEAST
            && counts_types(w, &ex.ce)
        {
            cond_x |= 1 << xi;
        }
    }
    let cond_x = if yw & cf::CHARS_TYPES != 0 { cond_x } else { 0 };
    let slots = !((fixed && !output_check) || yw & xr == 0);
    if cond_x == 0 && !slots {
        return Ok(false);
    }
    let hit = |c: &trial::Copy| {
        let si = usize::from(c.slot);
        w.walk.get(si).is_some_and(|before| {
            c.entry != *before
                && slot_depends(
                    w,
                    buf,
                    x_mask,
                    (fixed, output_check),
                    (before, &c.entry),
                    si,
                )
        })
    };
    if cond_x == 0 {
        return trial::any_copy(w, buf, y_mask, hit);
    }
    let mut copies = [trial::Copy::ZERO; MAX];
    let n = match trial::applies_group(w, buf, y_mask, &mut copies) {
        Ok(n) => n,
        Err(DeriveError::Capacity(_)) => {
            return provides_windowed(w, buf, y_mask, (cond_x, slots), hit);
        }
        Err(e) => return Err(e),
    };
    let over = copies.get(..n).unwrap_or(&[]);
    let mut xm = cond_x;
    while xm != 0 {
        let xi = xm.trailing_zeros() as usize;
        xm &= xm - 1;
        let Some(ex) = buf.get(xi) else {
            continue;
        };
        if w.cond_holds(&ex.ce) != w.cond_holds_over(&ex.ce, over) {
            return Ok(true);
        }
    }
    Ok(slots && over.iter().any(hit))
}

/// [`provides`] past [`MAX`] trial copies (#1994): the condition counts and
/// the per-slot test run window by window ([`trial::windowed`]).
#[cold]
#[inline(never)]
fn provides_windowed(
    w: &Walk<'_, '_>,
    buf: &[Entry],
    y_mask: u32,
    (cond_x, slots): (u32, bool),
    mut hit: impl FnMut(&trial::Copy) -> bool,
) -> Result<bool, DeriveError> {
    let fill =
        |win, out: &mut [trial::Copy; MAX]| trial::applies_group_in(w, buf, y_mask, win, out);
    let mut xm = cond_x;
    while xm != 0 {
        let xi = xm.trailing_zeros() as usize;
        xm &= xm - 1;
        let Some(ex) = buf.get(xi) else {
            continue;
        };
        if w.cond_holds(&ex.ce) != trial::holds_over_windowed(w, fill, &ex.ce)? {
            return Ok(true);
        }
    }
    Ok(slots && trial::windowed(w, fill, |cs, _| cs.iter().any(&mut hit))?)
}
