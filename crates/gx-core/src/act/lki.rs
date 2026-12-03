//! `gx-core::act::lki`: last-known-information snapshots for stack abilities
//! whose source leaves its zone while the ability is on the stack (CR 113.7a,
//! 608.2h), for departed members of a resolving batch trigger's event group
//! (CR 603.10a, 608.2h, 702.15c, 702.2e), and for a resolving stack object's
//! targets that leave their zone while it resolves (CR 608.2h, 400.7; the
//! frame's tail, `act::lki::target`).
//!
//! A triggered ability whose source had already left before `TriggerPut` holds
//! an `Lki` row in `cast_flags & LKI_MASK` (D17). An activated ability—or a
//! triggered ability whose source was still on the battlefield when it went on
//! the stack—has no `Lki` row yet; when a `ZoneMove` moves its `stack_source`
//! (whether as an activation cost such as `Sacrifice this` or by removal in
//! response), [`commit_watching`] pulls pre-batch `chars` and stores the
//! 48-byte `ChEntry` plus the source's pre-batch `attached` host word in the
//! stack ability's unused `choices` pool run (13 u32 words via `StackWord`, or
//! 14 with a trailing event-group word, freed automatically by `PopStack` and
//! copied by `CopyStack`).
//!
//! Cost: [`watching`] returns `false` on one empty-stack check when the stack
//! is empty and one `stack_source` compare per stack object when only spells
//! are on the stack; a target's capture is one frame-header read once a batch
//! moves an object and no source LKI is owed. The snapshot buffer lives only
//! in the cold capture path.

use gx_state::event::{EmitStore, Event, EventKind as K, emit, push_ability, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::ChEntry;
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::{Buffer, PullCx, Source, ViewId};

mod pending;
use pending::{
    PendingSnap, emit_pending_snaps, has_pending, pack_pending_lki, pending_awaits_lki,
    record_pending,
};

mod card;
pub(crate) use card::lki_card_slot;

mod target;
#[cfg(test)]
mod tests;
use target::{MAX_TARGETS, TargetSnap, target_watching};

use super::ActError;
use crate::replace::ReplError;

/// u32 words of a 48-byte `ChEntry` snapshot stored in `choices`.
const WORDS: usize = 12;

/// u32 words of one source-LKI snapshot in `choices`: the 12 `ChEntry` words
/// followed by the source's pre-batch `attached` host (`ObjRef::NONE` when
/// unattached; CR 113.7a, 608.2h). With an event-group word appended last, the
/// run is `SNAP_WORDS + 1` (`WORDS + 2`) words.
const SNAP_WORDS: usize = WORDS + 1;

/// Maximum stack abilities snapshotted in one batch (the largest layout's
/// `choices` pool holds `256 / 13 = 19` runs).
const MAX_SNAPS: usize = 24;

/// Byte offsets of `ChEntry.gen` and `ChEntry.changed` (derived dirty
/// counters, zeroed in snapshots so LKI bytes are canonical).
const DIRTY_START: usize = 28;
const DIRTY_END: usize = 32;

/// Byte offset of `ChEntry.changed`: unused as a dirty mask in an LKI copy, so
/// it carries the departing object's `cast_flags & kick::MASK` (CR 702.33d).
const CHANGED_OFFSET: usize = core::mem::offset_of!(ChEntry, changed);

/// The kick bits of slot `s` (`cast_flags & kick::MASK` for a non-ability
/// object, `0` for a stack ability object; CR 702.33d).
#[inline]
pub(crate) fn slot_kicks(s: &gx_state::store::d01_store_identity_zones::Slot) -> u16 {
    if s.stack_source == 0 {
        s.cast_flags & gx_prog::casting::kick::MASK
    } else {
        0
    }
}

/// Writes `kicks` (`cast_flags & kick::MASK`) into the `changed` bytes of a
/// 48-byte `ChEntry` LKI copy (`lki.toml`, CR 702.33d).
#[inline]
fn write_copy_kicks(copy: &mut [u8], kicks: u16) {
    if let Some(dst) = copy.get_mut(CHANGED_OFFSET..CHANGED_OFFSET + 2) {
        dst.copy_from_slice(&(kicks & gx_prog::casting::kick::MASK).to_le_bytes());
    }
}

/// Makes a 48-byte `ChEntry` LKI copy canonical: zeroes the derived dirty
/// counters `gen` and `changed`, then writes `kicks` into `changed`
/// (CR 608.2h, 702.33d).
#[inline]
pub(crate) fn canon_chars(copy: &mut [u8], kicks: u16) {
    if let Some(dirty) = copy.get_mut(DIRTY_START..DIRTY_END) {
        dirty.fill(0);
    }
    write_copy_kicks(copy, kicks);
}

/// Pre-batch slot state recorded in phase 2 for one batch row: zone, owner
/// byte (F10: a cease-to-exist move wipes the slot) and kick bits (CR 702.33d:
/// `ZoneMove` resets `cast_flags`).
#[derive(Clone, Copy)]
pub(crate) struct BeforeRow {
    pub(crate) zone: u8,
    pub(crate) owner: u8,
    pub(crate) kicks: u16,
}

impl BeforeRow {
    pub(crate) const NONE: Self = Self {
        zone: zone::NONE,
        owner: 0,
        kicks: 0,
    };

    /// Captures the pre-batch zone, owner byte and kick bits of `ev`'s subject
    /// from one slot lookup, and reports whether that slot has an attachment
    /// link (`attached != ObjRef::NONE`).
    pub(crate) fn capture<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> (Self, bool) {
        match ev.event_kind() {
            Some(K::ZoneMove) => {
                let r = g.regions();
                gx_state::store::resolve(r.slots, ObjRef::from_u32(ev.a))
                    .and_then(|si| r.slots.get(usize::from(si)))
                    .map_or((Self::NONE, false), |s| {
                        (
                            Self {
                                zone: s.zone,
                                owner: s.bits_owner,
                                kicks: slot_kicks(s),
                            },
                            s.attached != ObjRef::NONE.to_u32(),
                        )
                    })
            }
            Some(K::Unattach | K::Attach) => {
                let r = g.regions();
                let att = gx_state::store::resolve(r.slots, ObjRef::from_u32(ev.a))
                    .and_then(|si| r.slots.get(usize::from(si)))
                    .is_some_and(|s| s.attached != ObjRef::NONE.to_u32());
                (Self::NONE, att)
            }
            _ => (Self::NONE, false),
        }
    }

    /// Finds the pre-batch record phase 2 saved for moving object `obj`.
    pub(crate) fn find(before: &[Self], rows: &[Event], obj: u32) -> Option<Self> {
        rows.iter()
            .zip(before.iter())
            .find(|(ev, _)| ev.event_kind() == Some(K::ZoneMove) && ev.a == obj)
            .map(|(_, &b)| b)
    }
}

/// The pre-batch copy of the object `ev` moves (D4 phase 2, D17).
pub(super) fn lki_of<G: EmitStore + ?Sized>(
    g: &mut G,
    ev: &Event,
) -> Option<gx_state::store::d01_store_identity_zones::Slot> {
    if ev.event_kind() != Some(K::ZoneMove) {
        return None;
    }
    let r = g.regions();
    let si = gx_state::store::resolve(r.slots, ObjRef::from_u32(ev.a))?;
    r.slots.get(si as usize).copied()
}

/// Captures each `ZoneMove`, `Unattach`, or `Attach` row's pre-batch resolved
/// `attached` host into a cold stack array and invokes `f` with
/// `&hosts[..rows.len()]`. Kept `#[cold]` and `#[inline(never)]` so batches
/// with no attached moving or unattaching object pay zero stack space and zero
/// memset (CR 603.10c, 608.2h).
#[cold]
#[inline(never)]
pub(super) fn with_hosts<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &[Event],
    f: impl FnOnce(&mut G, &[u32]) -> Result<(), ActError>,
) -> Result<(), ActError> {
    let mut hosts = [0u32; crate::trigger::MAX_MATCHES];
    {
        let r = g.regions();
        for (dst, ev) in hosts.iter_mut().zip(rows) {
            if !matches!(ev.event_kind(), Some(K::ZoneMove | K::Unattach | K::Attach)) {
                continue;
            }
            let Some(si) = gx_state::store::resolve(r.slots, ObjRef::from_u32(ev.a)) else {
                continue;
            };
            let host = r.slots.get(usize::from(si)).map_or(0, |s| s.attached);
            if host != 0 && gx_state::store::resolve(r.slots, ObjRef::from_u32(host)).is_some() {
                *dst = host;
            }
        }
    }
    let n = rows.len().min(crate::trigger::MAX_MATCHES);
    f(g, hosts.get(..n).unwrap_or(&[]))
}

/// One stack ability's captured source `ChEntry` and pre-batch `attached` host
/// word (`words[WORDS]`, `ObjRef::NONE` when unattached), plus its preserved
/// event-group word when the ability already held a 1-word group handle in
/// `choices`.
#[derive(Clone, Copy)]
pub(super) struct Snap {
    stack_obj: u32,
    words: [u32; SNAP_WORDS],
    group_word: u32,
}

impl Snap {
    const ZERO: Self = Self {
        stack_obj: 0,
        words: [0; SNAP_WORDS],
        group_word: 0,
    };
}

/// Pre-batch LKI snapshots collected by [`with_snapshots`] for stack abilities,
/// pending triggers and the resolving object's targets whose sources are moved
/// by the batch.
#[derive(Clone, Copy)]
pub(super) struct Snaps<'a> {
    pub(super) stack: &'a [Snap],
    pub(super) pending: &'a [PendingSnap],
    /// The innermost `Resolve` frame's object the targets belong to.
    pub(super) target_obj: u32,
    pub(super) targets: &'a [TargetSnap],
}

impl Snaps<'_> {
    pub(super) const EMPTY: Self = Self {
        stack: &[],
        pending: &[],
        target_obj: 0,
        targets: &[],
    };

    pub(super) fn is_empty(self) -> bool {
        self.stack.is_empty() && self.pending.is_empty() && self.targets.is_empty()
    }
}

/// Whether `ev` is a non-creation `ZoneMove` naming a live object.
#[inline]
fn is_object_move(ev: &Event) -> bool {
    ev.event_kind() == Some(K::ZoneMove) && ev.cause != zone::Cause::Create as u8 && ev.a != 0
}

/// The tagged group word of a 1-word group-only `choices` run, if any.
fn group_only_word(choices: &[u32], choice_at: u16) -> Option<u32> {
    let (first, count) = stack_word::run(choice_at)?;
    if count != 1 {
        return None;
    }
    let w = *choices.get(first)?;
    gx_state::event::emit::decode_group(w).map(|_| w)
}

/// Whether `slot` on the stack is an ability awaiting LKI capture for `src`.
fn awaits_lki(
    s: &gx_state::store::d01_store_identity_zones::Slot,
    choices: &[u32],
    src: u32,
) -> bool {
    s.stack_source == src
        && (s.choice_at == 0 || group_only_word(choices, s.choice_at).is_some())
        && (s.cast_flags & push_ability::ACTIVATED != 0
            || s.cast_flags & push_ability::LKI_MASK == 0)
}

/// Whether any stack ability or live pending trigger names a source that a
/// `ZoneMove` in `rows` is about to move and does not yet hold source LKI, or
/// the batch moves a target of the resolving object (CR 113.7a, 608.2h).
#[inline]
pub(super) fn watching<G: EmitStore + ?Sized>(g: &mut G, rows: &[Event]) -> bool {
    if !rows.iter().any(is_object_move) {
        return false;
    }
    source_watching(g, rows) || target_watching(g, rows)
}

/// [`watching`]'s source half: a stack ability or live pending trigger whose
/// source is moved by the batch.
fn source_watching<G: EmitStore + ?Sized>(g: &mut G, rows: &[Event]) -> bool {
    let r = g.regions();
    let stack = zone::segment(r.order, r.zones, r.index, zone::stack(r.n));
    let stack_has_ability = !stack.is_empty()
        && stack.iter().any(|&slot| {
            r.slots.get(usize::from(slot)).is_some_and(|s| {
                s.stack_source != 0
                    && (s.choice_at == 0 || group_only_word(r.choices, s.choice_at).is_some())
            })
        });
    let pending_any = has_pending(r.pending.len(), r.pending_free);
    if !stack_has_ability && !pending_any {
        return false;
    }
    rows.iter().any(|ev| {
        is_object_move(ev)
            && ((stack_has_ability
                && stack.iter().any(|&slot| {
                    r.slots
                        .get(usize::from(slot))
                        .is_some_and(|s| awaits_lki(s, r.choices, ev.a))
                }))
                || (pending_any && pending_awaits_lki(r.pending, r.pending_free, ev.a)))
    })
}

/// Packs a 48-byte `ChEntry` slice into 12 u32 words (zeroing the derived
/// dirty counters `gen`, `changed` so LKI bytes are canonical, then writing the
/// departing slot's `kicks` into `changed`; CR 702.33d) followed by the
/// pre-batch `attached` `host` word (`ObjRef::NONE` when unattached; CR 113.7a,
/// 608.2h).
fn pack_entry(raw: &[u8], kicks: u16, host: u32) -> [u32; SNAP_WORDS] {
    let mut bytes = [0u8; 48];
    bytes.copy_from_slice(raw);
    canon_chars(&mut bytes, kicks);
    let mut words = [0u32; SNAP_WORDS];
    let (chunks, _) = bytes.as_chunks::<4>();
    for (w, &chunk) in words.iter_mut().zip(chunks) {
        *w = u32::from_le_bytes(chunk);
    }
    words[WORDS] = host;
    words
}

/// Appends snapshots for every stack ability awaiting LKI for moving object
/// `src` with packed characteristics and host word `words`.
/// Past `MAX_SNAPS` it is a capacity stall ([`ReplError::Staging`]), never a
/// silent drop of the rest.
fn record_for(
    slots: &[gx_state::store::d01_store_identity_zones::Slot],
    choices: &[u32],
    stack: &[u16],
    src: u32,
    words: [u32; SNAP_WORDS],
    snaps: &mut [Snap; MAX_SNAPS],
    n: &mut usize,
) -> Result<(), ReplError> {
    for &ab_slot in stack {
        let Some(ab) = slots
            .get(usize::from(ab_slot))
            .filter(|s| awaits_lki(s, choices, src))
        else {
            continue;
        };
        let stack_obj = ObjRef {
            slot: ab_slot,
            incarnation: ab.incarnation,
        }
        .to_u32();
        if snaps
            .get(..*n)
            .is_some_and(|s| s.iter().any(|x| x.stack_obj == stack_obj))
        {
            continue;
        }
        let dst = snaps.get_mut(*n).ok_or(ReplError::Staging)?;
        let group_word = group_only_word(choices, ab.choice_at).unwrap_or(0);
        *dst = Snap {
            stack_obj,
            words,
            group_word,
        };
        *n += 1;
    }
    Ok(())
}

/// Captures pre-batch `ChEntry` and `Lki` snapshots for every stack ability
/// and live pending trigger whose source is moved by `rows`, then invokes `f`
/// with the collected slices. Kept `#[cold]` and `#[inline(never)]` so the
/// normal path pays zero stack space.
#[cold]
#[inline(never)]
pub(super) fn with_snapshots<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    f: impl FnOnce(&mut G, &mut G::Derived, &mut PullCx<'_>, Snaps<'_>) -> Result<(), ActError>,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
    let mut snaps = [Snap::ZERO; MAX_SNAPS];
    let mut n = 0usize;
    let mut pending_snaps = [PendingSnap::ZERO; MAX_SNAPS];
    let mut pn = 0usize;
    let mut target_snaps = [TargetSnap::ZERO; MAX_TARGETS];
    let mut tn = 0usize;
    let tail = target::target_tail(g);
    {
        let v = d.view();
        let r = g.regions();
        let stack = zone::segment(r.order, r.zones, r.index, zone::stack(r.n));
        let pending_any = has_pending(r.pending.len(), r.pending_free);
        let capture_ctl = pending_any || tail.is_some();
        for ev in rows {
            if !is_object_move(ev) {
                continue;
            }
            let Some(src_si) = gx_state::store::resolve(r.slots, ObjRef::from_u32(ev.a)) else {
                continue;
            };
            let Some(src_slot) = r.slots.get(usize::from(src_si)) else {
                continue;
            };
            let kicks = slot_kicks(src_slot);
            let host = if src_slot.attached != ObjRef::NONE.to_u32()
                && gx_state::store::resolve(r.slots, ObjRef::from_u32(src_slot.attached)).is_some()
            {
                src_slot.attached
            } else {
                ObjRef::NONE.to_u32()
            };
            let at = 48 * usize::from(src_si);
            let Some(raw) = v.chars.get(at..at + 48) else {
                continue;
            };
            let ctl = if capture_ctl {
                chars::get(&v, usize::from(src_si))
                    .map_or(src_slot.controller(), |ch| ch.controller())
            } else {
                0
            };
            if !stack.is_empty() {
                record_for(
                    r.slots,
                    r.choices,
                    stack,
                    ev.a,
                    pack_entry(raw, kicks, host),
                    &mut snaps,
                    &mut n,
                )?;
            }
            if pending_any && pending_awaits_lki(r.pending, r.pending_free, ev.a) {
                let lki_words = pack_pending_lki(ev, src_si, src_slot, raw, host, ctl);
                record_pending(
                    r.pending,
                    r.pending_free,
                    ev.a,
                    lki_words,
                    &mut pending_snaps,
                    &mut pn,
                )?;
            }
            if let Some(t) = tail.as_ref() {
                target::record(
                    ev,
                    target::Packed {
                        si: src_si,
                        slot: src_slot,
                        raw,
                        host,
                        ctl,
                    },
                    t,
                    &mut target_snaps,
                    &mut tn,
                );
            }
        }
    }
    let collected = Snaps {
        stack: snaps.get(..n).unwrap_or(&[]),
        pending: pending_snaps.get(..pn).unwrap_or(&[]),
        target_obj: tail.as_ref().map_or(0, |t| t.obj()),
        targets: target_snaps.get(..tn).unwrap_or(&[]),
    };
    f(g, d, pcx, collected)
}

/// Emits the `StackWord` (`CHOICES` pool), `PendingLki` and `TargetLki` events
/// for `snaps` inside the batch's undo guard, before the batch's `ZoneMove`
/// rows run.
#[cold]
#[inline(never)]
pub(super) fn emit_snaps<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    snaps: Snaps<'_>,
    batch: u16,
) -> Result<(), ActError> {
    for snap in snaps.stack {
        let total = if snap.group_word != 0 {
            let rel = stack_word::c(stack_word::CHOICES, 0, 1) | stack_word::RELEASE;
            let ev = Event::new(K::StackWord, batch)
                .with_a(snap.stack_obj)
                .with_c(rel);
            emit::<J, L, G>(g, d, log, &ev, &[]).map_err(|err| ActError::Emit { row: 0, err })?;
            SNAP_WORDS + 1
        } else {
            SNAP_WORDS
        };
        for (i, &w) in snap.words.iter().enumerate() {
            let c = stack_word::c(stack_word::CHOICES, i as u8, total as u8);
            let ev = Event::new(K::StackWord, batch)
                .with_a(snap.stack_obj)
                .with_b(w)
                .with_c(c);
            emit::<J, L, G>(g, d, log, &ev, &[]).map_err(|err| ActError::Emit { row: 0, err })?;
        }
        if snap.group_word != 0 {
            let c = stack_word::c(stack_word::CHOICES, SNAP_WORDS as u8, total as u8);
            let ev = Event::new(K::StackWord, batch)
                .with_a(snap.stack_obj)
                .with_b(snap.group_word)
                .with_c(c);
            emit::<J, L, G>(g, d, log, &ev, &[]).map_err(|err| ActError::Emit { row: 0, err })?;
        }
    }
    emit_pending_snaps::<J, L, G>(g, d, log, snaps.pending, batch)?;
    target::emit_target_snaps::<J, L, G>(g, d, log, snaps.target_obj, snaps.targets, batch)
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
    let r = g.regions();
    let obj = r.slots.get(si)?;
    if obj.stack_source != src {
        return None;
    }
    if obj.cast_flags & ACTIVATED == 0
        && let Some(row) = (obj.cast_flags & LKI_MASK).checked_sub(1)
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
    let top = {
        let r = g.regions();
        usize::from(*zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).first()?)
    };
    ability_source_lki(g, top, src).or_else(|| top_group_lki(g, top, src))
}

/// Finds the held `Lki` row of `obj` directly from its stored LKI row index
/// inside event group `group_at` (CR 603.10a, 608.2h, 400.7).
fn group_lki_row<G: EmitStore + ?Sized>(
    g: &mut G,
    group_at: u16,
    obj: u32,
) -> Option<gx_state::store::d01_store_identity_zones::Lki> {
    let (first, count) = stack_word::run(group_at)?;
    let r = g.regions();
    for &t in r.targets.get(first..first + count)? {
        if t.incarnation != 0 {
            continue;
        }
        let row = usize::from(t.slot);
        let free = r
            .lki_free
            .get(row / 32)
            .is_none_or(|w| w & (1 << (row % 32)) != 0);
        if !free && let Some(&l) = r.lki.get(row).filter(|l| l.old == obj) {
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
fn top_source_lki_row<G: EmitStore + ?Sized>(
    g: &mut G,
    src: u32,
) -> Option<gx_state::store::d01_store_identity_zones::Lki> {
    use push_ability::{ACTIVATED, LKI_MASK};
    let r = g.regions();
    let top = usize::from(*zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).first()?);
    let obj = r.slots.get(top)?;
    if obj.stack_source != src || obj.cast_flags & ACTIVATED != 0 {
        return None;
    }
    let row = (obj.cast_flags & LKI_MASK).checked_sub(1)?;
    r.lki
        .get(usize::from(row))
        .copied()
        .filter(|l| l.old == src)
}

/// Last-known host word recorded in the top stack ability's source-LKI
/// `choices` snapshot (word `WORDS` of a `SNAP_WORDS` or `SNAP_WORDS + 1` run;
/// CR 113.7a, 608.2h).
fn top_source_snap_host<G: EmitStore + ?Sized>(g: &mut G, src: u32) -> Option<u32> {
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
    let host = top_source_lki_row(g, obj)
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
    let l = top_source_lki_row(g, obj).or_else(|| group_lki_row(g, group?, obj))?;
    Some(resolve_phased_in_host(g, l.attached))
}
