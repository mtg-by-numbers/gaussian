//! `gx-core::act::lki::read`: read-side LKI lookups for departed ability
//! sources, event-group members, targets of the resolving object, and pre-batch
//! attachment hosts (CR 113.7a, 400.7, 603.10a, 603.10c, 608.2h, 702.2e,
//! 702.15c, 702.26b, 702.33d).
//!
//! Design: [08 "LKI"](../../../../docs/hld/08-triggers.md) and
//! [04 "Data"](../../../../docs/hld/04-control-stack.md).

use gx_state::event::emit::{NO_LKI, RESOLVE_KIND, RESOLVE_OBJ, SUBJECT_SEAT, frame};
use gx_state::event::{EmitStore, push_ability, stack_word};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::d06_layers::ChEntry;
use gx_state::zone;
use gx_view::chars;

use super::{SNAP_WORDS, WORDS, target};

/// Whether a `choices` run of `count` words holds a source-LKI snapshot, with
/// no tag word at all or with a modal trigger's mode word and its event-group
/// word after it (CR 603.3c, 700.2a, D-ARCH1).
fn snap_run(count: usize) -> bool {
    (SNAP_WORDS..=SNAP_WORDS + gx_state::event::emit::MAX_TAG_WORDS).contains(&count)
}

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
    if !snap_run(count) {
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

/// Stack slot of the currently resolving object: walks the control frame stack
/// from top down for the innermost `Resolve` frame, resolves its
/// `FrameResolve.obj` and verifies it is still on the stack (CR 608.2g: a
/// spell cast during resolution sits above it at `stack.first()`). Falls back
/// to `stack.first()` only when no `Resolve` frame exists on the control stack.
fn resolving_stack_slot<G: EmitStore + ?Sized>(g: &mut G) -> Option<usize> {
    let r = g.regions();
    let stack = zone::stack(r.n);
    let used = r.control.used as usize;
    if r.control.depth > 0 && used <= r.frames.len() {
        let mut at = r.control.top as usize;
        for _ in 0..r.control.depth {
            let h = r.frames.get(at..at + frame::HEADER)?;
            let size = u16::from_le_bytes([*h.get(frame::SIZE)?, *h.get(frame::SIZE + 1)?]);
            let below = u16::from_le_bytes([*h.get(frame::BELOW)?, *h.get(frame::BELOW + 1)?]);
            if *h.first()? == RESOLVE_KIND {
                if (size as usize) < FrameResolve::SIZE {
                    return None;
                }
                let obj = u32::from_le_bytes(
                    r.frames
                        .get(at + RESOLVE_OBJ..at + RESOLVE_OBJ + 4)?
                        .try_into()
                        .ok()?,
                );
                let si = usize::from(gx_state::store::resolve(r.slots, ObjRef::from_u32(obj))?);
                return r
                    .slots
                    .get(si)
                    .is_some_and(|s| s.zone == stack)
                    .then_some(si);
            }
            if below == frame::NONE_BELOW {
                break;
            }
            at = below as usize;
        }
    }
    zone::segment(r.order, r.zones, r.index, stack)
        .first()
        .copied()
        .map(usize::from)
}

/// The characteristics of departed source `src` as the resolving stack
/// object holds them (CR 113.7a, 603.10a, 608.2g, 608.2h, 702.15c, 702.2e),
/// either as the ability's own source or as a departed member of its event
/// group. Runs only when `src` no longer resolves: locates the resolving
/// object via [`resolving_stack_slot`] and reads its LKI or choices snapshot,
/// falling back to its held event group on a miss.
pub(crate) fn held_source_lki<G: EmitStore + ?Sized>(g: &mut G, src: u32) -> Option<ChEntry> {
    if src == 0 {
        return None;
    }
    let top = resolving_stack_slot(g)?;
    ability_source_lki(g, top, src).or_else(|| top_group_lki(g, top, src))
}

/// Finds the held `Lki` row of `obj` directly from its stored LKI row index
/// inside event group `group_at` (CR 603.10a, 608.2h, 400.7).
pub(crate) fn group_lki_row<G: EmitStore + ?Sized>(
    g: &mut G,
    group_at: u16,
    obj: u32,
) -> Option<Lki> {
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

/// Last-known characteristics of a departed ability source, delayed named
/// subject, or event-group member (CR 113.7a, 603.10a, 603.10c, 608.2h), or of
/// a target of the resolving object (CR 608.2h, 400.7): the resolving frame's
/// LKI tail answers last.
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
            let l = top_subject_lki_row(g, obj)?;
            Some(chars::from_bytes(&l.chars_copy))
        })
        .or_else(|| {
            let l = group_lki_row(g, group?, obj)?;
            Some(chars::from_bytes(&l.chars_copy))
        })
        .or_else(|| {
            let l = target::held_target_lki(g, obj)?;
            Some(chars::from_bytes(&l.chars_copy))
        })
}

/// Owner of a departed ability source, delayed named subject, or event-group
/// member from its held `Lki` row, or of a target of the resolving object from
/// the frame's LKI tail (CR 603.10a, 603.10c, 608.2h).
pub(crate) fn held_lki_owner<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    obj: u32,
) -> Option<u32> {
    if obj == 0 {
        return None;
    }
    if let Some(l) = top_source_lki_row(g, obj).or_else(|| top_subject_lki_row(g, obj)) {
        return Some(u32::from(l.owner()));
    }
    if let Some(l) = group.and_then(|at| group_lki_row(g, at, obj)) {
        return Some(u32::from(l.owner()));
    }
    let l = target::held_target_lki(g, obj)?;
    Some(u32::from(l.owner()))
}

/// Kick bits (`cast_flags & kick::MASK`) of a departed ability source, delayed
/// named subject, or event-group member from its held LKI copy (CR 702.33d,
/// 608.2h).
pub(crate) fn held_lki_kicks<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    obj: u32,
) -> Option<u16> {
    held_lki(g, group, obj).map(|e| e.changed & gx_prog::casting::kick::MASK)
}

/// Triggered stack ability `si`'s held `Lki` row for departed source `src`
/// (`cast_flags & LKI_MASK`, D17; CR 113.7a, 608.2g, 608.2h).
fn stack_source_lki_row<G: EmitStore + ?Sized>(g: &mut G, si: usize, src: u32) -> Option<Lki> {
    use push_ability::{ACTIVATED, LKI_MASK};
    if src == 0 {
        return None;
    }
    let r = g.regions();
    let obj = r.slots.get(si)?;
    if obj.stack_source != src || obj.cast_flags & ACTIVATED != 0 {
        return None;
    }
    let row = usize::from((obj.cast_flags & LKI_MASK).checked_sub(1)?);
    if lki_is_free(r.lki_free, row) {
        return None;
    }
    r.lki.get(row).copied().filter(|l| l.old == src)
}

/// Resolving triggered ability's held `Lki` row for departed source `src`
/// (`cast_flags & LKI_MASK`, D17; CR 113.7a, 608.2g, 608.2h).
fn top_source_lki_row<G: EmitStore + ?Sized>(g: &mut G, src: u32) -> Option<Lki> {
    let top = resolving_stack_slot(g)?;
    stack_source_lki_row(g, top, src)
}

/// Pending trigger's held `Lki` row for departed source `src` before
/// `TriggerPut` moves it onto a stack object (CR 603.3d, 400.7e).
fn pending_source_lki_row<G: EmitStore + ?Sized>(g: &mut G, src: u32) -> Option<Lki> {
    let r = g.regions();
    for (i, p) in r.pending.iter().enumerate() {
        if lki_is_free(r.pending_free, i) || p.source != src || p.source_lki == NO_LKI {
            continue;
        }
        let row = usize::from(p.source_lki);
        if !lki_is_free(r.lki_free, row)
            && let Some(&l) = r.lki.get(row).filter(|l| l.old == src)
        {
            return Some(l);
        }
    }
    None
}

/// The public-zone `new_ref` of `Lki` row `l` when `l.to` is public and that
/// exact incarnation is still live and phased in in `l.to` (CR 400.2, 400.7,
/// 400.7e, 702.26b, 704.5d); `0` otherwise.
fn public_new_ref<G: EmitStore + ?Sized>(g: &mut G, l: &Lki) -> u32 {
    let r = g.regions();
    if !zone::kind(l.to, r.n).is_public() || l.new_ref == 0 {
        return 0;
    }
    let Some(si) = gx_state::store::resolve(r.slots, ObjRef::from_u32(l.new_ref)) else {
        return 0;
    };
    let ok = r
        .slots
        .get(usize::from(si))
        .is_some_and(|s| s.zone == l.to && s.status & zone::status::PHASED_OUT == 0);
    if ok { l.new_ref } else { 0 }
}

/// `obj` itself when it is still live and phased in in a public zone (e.g. a
/// self-ETB trigger whose source has not moved again); `0` otherwise.
fn live_public_obj<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> u32 {
    let r = g.regions();
    let Some(si) = gx_state::store::resolve(r.slots, ObjRef::from_u32(obj)) else {
        return 0;
    };
    let ok = r.slots.get(usize::from(si)).is_some_and(|s| {
        zone::kind(s.zone, r.n).is_public() && s.status & zone::status::PHASED_OUT == 0
    });
    if ok { obj } else { 0 }
}

/// Source card object reference (`FilterCx::source_card`) for target legality
/// or recheck of an ability with source `source` and stack object `q`
/// (CR 400.2, 400.7, 400.7e, 603.6, 704.5d).
#[cold]
#[inline(never)]
pub(crate) fn source_card_for_target<G: EmitStore + ?Sized>(g: &mut G, source: u32, q: u32) -> u32 {
    if source == 0 {
        return 0;
    }
    let stack_si = (q != 0 && q != source)
        .then(|| gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(q)))
        .flatten()
        .map(usize::from);
    if let Some(si) = stack_si {
        if let Some(l) = stack_source_lki_row(g, si, source) {
            return public_new_ref(g, &l);
        }
    } else if let Some(l) = pending_source_lki_row(g, source) {
        return public_new_ref(g, &l);
    }
    live_public_obj(g, source)
}

/// Source card object reference (`FilterCx::source_card`) for a filter
/// evaluated inside a resolving routine (CR 400.2, 400.7, 400.7e, 603.6,
/// 704.5d).
#[cold]
#[inline(never)]
pub(crate) fn source_card_for_resolving<G: EmitStore + ?Sized>(g: &mut G, source: u32) -> u32 {
    if source == 0 {
        return 0;
    }
    if let Some(l) = top_source_lki_row(g, source) {
        return public_new_ref(g, &l);
    }
    live_public_obj(g, source)
}

/// Resolving triggered ability's held subject `Lki` row (`cast_x`, D17; CR
/// 603.10a, 603.10c, 608.2g, 608.2h), used by delayed named triggers where
/// `TriggerPut` copies `p.subject_lki` into `cast_x`.
fn top_subject_lki_row<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> Option<Lki> {
    use push_ability::ACTIVATED;
    if obj == 0 {
        return None;
    }
    let top = resolving_stack_slot(g)?;
    let r = g.regions();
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

/// Last-known host word recorded in the resolving stack ability's source-LKI
/// `choices` snapshot (word `WORDS` of a snapshot run, before its tag words;
/// CR 113.7a, 608.2g, 608.2h).
fn top_source_snap_host<G: EmitStore + ?Sized>(g: &mut G, src: u32) -> Option<u32> {
    if src == 0 {
        return None;
    }
    let top = resolving_stack_slot(g)?;
    let r = g.regions();
    let obj = r.slots.get(top)?;
    if obj.stack_source != src {
        return None;
    }
    let (first, count) = stack_word::run(obj.choice_at)?;
    if !snap_run(count) {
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

/// The facts word a departed ability source, delayed named subject, or
/// event-group member holds in its `Lki` row (D-ARCH1), in the order
/// [`held_lki`] reads the rows: its spill-pool entry of kind
/// `lki_spill_kind::FACTS` (`layouts/06-lki-spill.toml`).
pub(crate) fn held_lki_facts<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    obj: u32,
) -> Option<u64> {
    if obj == 0 {
        return None;
    }
    let l = top_source_lki_row(g, obj)
        .or_else(|| top_subject_lki_row(g, obj))
        .or_else(|| group.and_then(|at| group_lki_row(g, at, obj)))
        .or_else(|| target::held_target_lki(g, obj))?;
    let r = g.regions();
    gx_state::event::emit::lki_row_facts(&l, r.lki_spill)
}

/// The facts word held in the resolving stack ability's source-LKI `choices`
/// snapshot, at words `WORDS + 1` (low) and `WORDS + 2` (high) of a snapshot
/// run (D-ARCH1; CR 113.7a, 608.2h).
pub(crate) fn top_source_snap_facts<G: EmitStore + ?Sized>(g: &mut G, src: u32) -> Option<u64> {
    if src == 0 {
        return None;
    }
    let top = resolving_stack_slot(g)?;
    let r = g.regions();
    let obj = r.slots.get(top)?;
    if obj.stack_source != src {
        return None;
    }
    let (first, count) = stack_word::run(obj.choice_at)?;
    if !snap_run(count) {
        return None;
    }
    let lo = *r.choices.get(first + WORDS + 1)?;
    let hi = *r.choices.get(first + WORDS + 2)?;
    Some(u64::from(lo) | u64::from(hi) << 32)
}
