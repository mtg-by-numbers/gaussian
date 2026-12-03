//! `gx-core::act::lki::read`: read-side LKI lookups for departed ability
//! sources, event-group members, targets of the resolving object, and pre-batch
//! attachment hosts (CR 113.7a, 400.7, 603.10a, 603.10c, 608.2h, 702.2e,
//! 702.15c, 702.26b, 702.33d).
//!
//! Design: [08 "LKI"](../../../../docs/hld/08-triggers.md) and
//! [04 "Data"](../../../../docs/hld/04-control-stack.md).

use gx_state::event::emit::SUBJECT_SEAT;
use gx_state::event::{EmitStore, push_ability, stack_word};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d06_layers::ChEntry;
use gx_state::zone;
use gx_view::chars;

use super::{SNAP_WORDS, WORDS, target};

/// Whether `row` in `lki` is currently free (or out of range of `lki_free`).
#[inline]
fn lki_is_free(lki_free: &[u32], row: usize) -> bool {
    lki_free
        .get(row / 32)
        .is_none_or(|w| w & (1 << (row % 32)) != 0)
}

/// The last-known characteristics of departed source `src` held by stack
/// ability slot `si` (CR 113.7a, 608.2h): first a triggered ability's `Lki`
/// row (`cast_flags & LKI_MASK`, D17), then a `ChEntry` snapshotted into the
/// ability's `choices` pool run when `src` left its zone.
pub(crate) fn ability_source_lki<G: EmitStore + ?Sized>(
    g: &mut G,
    si: usize,
    src: u32,
) -> Option<ChEntry> {
    use push_ability::{ACTIVATED, LKI_MASK};
    if src == 0 {
        return None;
    }
    let r = g.regions();
    let obj = r.slots.get(si)?;
    if obj.stack_source != src {
        return None;
    }
    if obj.cast_flags & ACTIVATED == 0
        && let Some(row) = (obj.cast_flags & LKI_MASK).checked_sub(1)
        && !lki_is_free(r.lki_free, usize::from(row))
        && let Some(l) = r.lki.get(usize::from(row)).filter(|l| l.old == src)
    {
        return Some(chars::from_bytes(&l.chars_copy));
    }
    let (first, count) = stack_word::run(obj.choice_at)?;
    if count != SNAP_WORDS && count != SNAP_WORDS + 1 {
        return None;
    }
    let words = r.choices.get(first..first + WORDS)?;
    let mut bytes = [0u8; 48];
    let (chunks, _) = bytes.as_chunks_mut::<4>();
    for (dst, &w) in chunks.iter_mut().zip(words) {
        *dst = w.to_le_bytes();
    }
    Some(chars::from_bytes(&bytes))
}

/// Last-known characteristics of departed event-group member `src` held by
/// stack ability slot `si` (CR 603.10a, 608.2h, 702.15c, 702.2e).
#[cold]
#[inline(never)]
fn top_group_lki<G: EmitStore + ?Sized>(g: &mut G, si: usize, src: u32) -> Option<ChEntry> {
    let (group_at, has_lki) = {
        let r = g.regions();
        gx_state::event::emit::ability_group(r.slots, r.choices, si)?
    };
    if !has_lki {
        return None;
    }
    let l = group_lki_row(g, group_at, src)?;
    Some(chars::from_bytes(&l.chars_copy))
}

/// The characteristics of departed source `src` as the resolving stack
/// object holds them (the top of the stack, CR 113.7a, 603.10a, 608.2h,
/// 702.15c, 702.2e), either as the ability's own source or as a departed
/// member of its event group. Runs only when `src` no longer resolves: one
/// stack read and one LKI or choices read, falling back to the resolving
/// ability's held event group on a miss.
pub(crate) fn held_source_lki<G: EmitStore + ?Sized>(g: &mut G, src: u32) -> Option<ChEntry> {
    if src == 0 {
        return None;
    }
    let top = {
        let r = g.regions();
        usize::from(*zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).first()?)
    };
    ability_source_lki(g, top, src).or_else(|| top_group_lki(g, top, src))
}

/// Finds the held `Lki` row of `obj` directly from its stored LKI row index
/// inside event group `group_at` (CR 603.10a, 608.2h, 400.7).
fn group_lki_row<G: EmitStore + ?Sized>(g: &mut G, group_at: u16, obj: u32) -> Option<Lki> {
    let (first, count) = stack_word::run(group_at)?;
    let r = g.regions();
    for &t in r.targets.get(first..first + count)? {
        if t.incarnation != 0 {
            continue;
        }
        let row = usize::from(t.slot);
        if !lki_is_free(r.lki_free, row)
            && let Some(&l) = r.lki.get(row).filter(|l| l.old == obj)
        {
            return Some(l);
        }
    }
    None
}

/// Last-known characteristics of a departed ability source or event-group
/// member (CR 113.7a, 603.10a, 608.2h), or of a target of the resolving object
/// (CR 608.2h, 400.7): the resolving frame's LKI tail answers last.
pub(crate) fn held_lki<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    obj: u32,
) -> Option<ChEntry> {
    if obj == 0 {
        return None;
    }
    held_source_lki(g, obj)
        .or_else(|| {
            let l = group_lki_row(g, group?, obj)?;
            Some(chars::from_bytes(&l.chars_copy))
        })
        .or_else(|| {
            let l = target::held_target_lki(g, obj)?;
            Some(chars::from_bytes(&l.chars_copy))
        })
}

/// Owner of a departed event-group member from its held `Lki` row, or of a
/// target of the resolving object from the frame's LKI tail (CR 608.2h):
/// other departed sources return `None`.
pub(crate) fn held_lki_owner<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    obj: u32,
) -> Option<u32> {
    if obj == 0 {
        return None;
    }
    if let Some(l) = group.and_then(|at| group_lki_row(g, at, obj)) {
        return Some(u32::from(l.owner()));
    }
    let l = target::held_target_lki(g, obj)?;
    Some(u32::from(l.owner()))
}

/// Kick bits (`cast_flags & kick::MASK`) of a departed ability source or
/// event-group member from its held LKI copy (CR 702.33d, 608.2h).
pub(crate) fn held_lki_kicks<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    obj: u32,
) -> Option<u16> {
    held_lki(g, group, obj).map(|e| e.changed & gx_prog::casting::kick::MASK)
}

/// Triggered ability's held `Lki` row for departed source `src` on top of the
/// stack (`cast_flags & LKI_MASK`, D17; CR 113.7a, 608.2h).
fn top_source_lki_row<G: EmitStore + ?Sized>(g: &mut G, src: u32) -> Option<Lki> {
    use push_ability::{ACTIVATED, LKI_MASK};
    if src == 0 {
        return None;
    }
    let r = g.regions();
    let top = usize::from(*zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).first()?);
    let obj = r.slots.get(top)?;
    if obj.stack_source != src || obj.cast_flags & ACTIVATED != 0 {
        return None;
    }
    let row = usize::from((obj.cast_flags & LKI_MASK).checked_sub(1)?);
    if lki_is_free(r.lki_free, row) {
        return None;
    }
    r.lki.get(row).copied().filter(|l| l.old == src)
}

/// Triggered ability's held subject `Lki` row on top of the stack (`cast_x`,
/// D17; CR 603.10c, 608.2h), used by delayed named `Unattach` triggers where
/// `TriggerPut` copies `p.subject_lki` into `cast_x`.
fn top_subject_lki_row<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> Option<Lki> {
    use push_ability::ACTIVATED;
    if obj == 0 {
        return None;
    }
    let r = g.regions();
    let top = usize::from(*zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).first()?);
    let s = r.slots.get(top)?;
    if s.stack_source == 0 || s.cast_flags & (ACTIVATED | SUBJECT_SEAT) != 0 {
        return None;
    }
    let row = usize::from(s.cast_x.checked_sub(1)?);
    if lki_is_free(r.lki_free, row) {
        return None;
    }
    r.lki.get(row).copied().filter(|l| l.old == obj)
}

/// Last-known host word recorded in the top stack ability's source-LKI
/// `choices` snapshot (word `WORDS` of a `SNAP_WORDS` or `SNAP_WORDS + 1` run;
/// CR 113.7a, 608.2h).
fn top_source_snap_host<G: EmitStore + ?Sized>(g: &mut G, src: u32) -> Option<u32> {
    if src == 0 {
        return None;
    }
    let r = g.regions();
    let top = usize::from(*zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).first()?);
    let obj = r.slots.get(top)?;
    if obj.stack_source != src {
        return None;
    }
    let (first, count) = stack_word::run(obj.choice_at)?;
    if count != SNAP_WORDS && count != SNAP_WORDS + 1 {
        return None;
    }
    r.choices.get(first + WORDS).copied()
}

fn resolve_phased_in_host<G: EmitStore + ?Sized>(g: &mut G, host: u32) -> Option<u32> {
    let r = g.regions();
    let ok = host != 0
        && gx_state::store::resolve(r.slots, ObjRef::from_u32(host))
            .and_then(|hi| r.slots.get(usize::from(hi)))
            .is_some_and(|s| s.status & zone::status::PHASED_OUT == 0);
    ok.then_some(host)
}

/// Last-known host (`Lki.attached` or source-snapshot host word) of a departed
/// ability source, event-group member or target of the resolving object
/// (CR 113.7a, 603.10c, 608.2h), returned
/// only when that host resolves and is phased in now (CR 400.7, 702.26b).
#[cold]
#[inline(never)]
pub(crate) fn held_lki_host<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    obj: u32,
) -> Option<u32> {
    if obj == 0 {
        return None;
    }
    let host = top_source_lki_row(g, obj)
        .or_else(|| top_subject_lki_row(g, obj))
        .map(|l| l.attached)
        .or_else(|| top_source_snap_host(g, obj))
        .or_else(|| {
            group
                .and_then(|at| group_lki_row(g, at, obj))
                .map(|l| l.attached)
        })
        .or_else(|| target::held_target_lki(g, obj).map(|l| l.attached))?;
    resolve_phased_in_host(g, host)
}

/// Pre-batch attached host held on the top stack ability's `Lki` row or its
/// event group's row, for a still-live source or group member `obj` (a
/// resolving `On::Unattached` trigger from `Unattach` or host-change `Attach`;
/// CR 603.10c, 608.2h). `None` when no row is held (caller reads live
/// `attached_of`), `Some(Some(host))` when the captured host still resolves
/// and is phased in, `Some(None)` when it is gone or phased out, so a
/// re-attached permanent never falls back to its new host.
#[cold]
#[inline(never)]
pub(crate) fn held_live_lki_host<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    obj: u32,
) -> Option<Option<u32>> {
    if obj == 0 {
        return None;
    }
    let l = top_source_lki_row(g, obj)
        .or_else(|| top_subject_lki_row(g, obj))
        .or_else(|| group_lki_row(g, group?, obj))?;
    Some(resolve_phased_in_host(g, l.attached))
}
