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
//! 48-byte `ChEntry`, the source's pre-batch `attached` host word and its facts
//! word (D-ARCH1) in the stack ability's unused `choices` pool run (15 u32
//! words via `StackWord`, then its event-group word and a modal trigger's mode
//! word, CR 603.3c: 16 or 17 in all, freed automatically by `PopStack` and
//! copied by `CopyStack`).
//!
//! Cost: [`watching`] returns `false` on one empty-stack check when the stack
//! is empty and one `stack_source` compare per stack object when only spells
//! are on the stack; a target's capture is one frame-header read once a batch
//! moves an object and no source LKI is owed. The snapshot buffer lives only
//! in the cold capture path.

use gx_state::event::emit::MAX_TAG_WORDS;
use gx_state::event::{EmitStore, Event, EventKind as K, emit, push_ability, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::ChEntry;
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::{Buffer, PullCx, Source, ViewId};

mod group;
use group::{GroupSnap, MAX_GROUP_SNAPS};

mod pending;
use pending::{
    PendingSnap, emit_pending_snaps, has_pending, pack_pending_lki, pending_awaits_lki,
    record_pending,
};

mod card;
pub(crate) use card::lki_card_slot;

mod read;
pub(crate) use read::*;

mod target;
#[cfg(test)]
mod tests;
use target::{MAX_TARGETS, TargetSnap, target_watching};

use super::ActError;
use crate::replace::ReplError;

/// u32 words of a 48-byte `ChEntry` snapshot stored in `choices`.
const WORDS: usize = 12;

/// u32 words of one source-LKI snapshot in `choices`: the 12 `ChEntry` words,
/// the source's pre-batch `attached` host (`ObjRef::NONE` when unattached;
/// CR 113.7a, 608.2h) and its facts word as two u32 words (low, high;
/// D-ARCH1). With an event-group word appended last, the run is
/// `SNAP_WORDS + 1` (`WORDS + 4`) words.
const SNAP_WORDS: usize = WORDS + 3;

/// Maximum stack abilities snapshotted in one batch (the largest layout's
/// `choices` pool holds `256 / 15 = 17` runs).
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
/// byte (F10: a cease-to-exist move wipes the slot), kick bits (CR 702.33d:
/// `ZoneMove` resets `cast_flags`) and facts word (D-ARCH1: `ZoneMove` clears
/// it, CR 400.7). Twelve bytes a row: the batch keeps one a row, so the whole
/// match list stays under the copy the compiler inlines.
#[derive(Clone, Copy)]
pub(crate) struct BeforeRow {
    /// The zone byte, the owner byte and the kick bits.
    meta: u32,
    /// The facts word, low then high.
    lo: u32,
    hi: u32,
}

impl BeforeRow {
    pub(crate) const NONE: Self = Self {
        meta: zone::NONE as u32,
        lo: 0,
        hi: 0,
    };

    const fn of(zone: u8, owner: u8, kicks: u16, facts: u64) -> Self {
        Self {
            meta: zone as u32 | (owner as u32) << 8 | (kicks as u32) << 16,
            lo: facts as u32,
            hi: (facts >> 32) as u32,
        }
    }

    /// The zone before the batch.
    pub(crate) const fn zone(self) -> u8 {
        self.meta as u8
    }
    /// The owner byte before the batch.
    pub(crate) const fn owner(self) -> u8 {
        (self.meta >> 8) as u8
    }
    /// The kick bits before the batch (`cast_flags & kick::MASK`).
    pub(crate) const fn kicks(self) -> u16 {
        (self.meta >> 16) as u16
    }
    /// The facts word before the batch (D-ARCH1).
    pub(crate) const fn facts(self) -> u64 {
        self.lo as u64 | (self.hi as u64) << 32
    }

    /// Captures the pre-batch zone, owner byte, kick bits and facts word of
    /// `ev`'s subject from one slot lookup, and reports whether that slot has
    /// an attachment link (`attached != ObjRef::NONE`).
    pub(crate) fn capture<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> (Self, bool) {
        match ev.event_kind() {
            Some(K::ZoneMove) => {
                let r = g.regions();
                gx_state::store::resolve(r.slots, ObjRef::from_u32(ev.a))
                    .and_then(|si| {
                        let facts = r.facts.get(usize::from(si)).copied().unwrap_or(0);
                        r.slots.get(usize::from(si)).map(|s| (s, facts))
                    })
                    .map_or((Self::NONE, false), |(s, facts)| {
                        (
                            Self::of(s.zone, s.bits_owner, slot_kicks(s), facts),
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
/// word (`words[WORDS]`, `ObjRef::NONE` when unattached), plus the tag words
/// the ability already held in `choices`: its event-group word and, for a
/// modal trigger, its mode word (CR 603.3c, 700.2a).
#[derive(Clone, Copy)]
pub(super) struct Snap {
    stack_obj: u32,
    words: [u32; SNAP_WORDS],
    tags: [u32; MAX_TAG_WORDS],
    tag_len: usize,
}

impl Snap {
    const ZERO: Self = Self {
        stack_obj: 0,
        words: [0; SNAP_WORDS],
        tags: [0; MAX_TAG_WORDS],
        tag_len: 0,
    };
}

/// Pre-batch LKI snapshots collected by [`with_snapshots`] for stack abilities,
/// pending triggers and the resolving object's targets whose sources are moved
/// by the batch.
#[derive(Clone, Copy)]
pub(super) struct Snaps<'a> {
    pub(super) stack: &'a [Snap],
    pub(super) pending: &'a [PendingSnap],
    pub(super) groups: &'a [GroupSnap],
    /// The innermost `Resolve` frame's object the targets belong to.
    pub(super) target_obj: u32,
    pub(super) targets: &'a [TargetSnap],
}

impl Snaps<'_> {
    pub(super) const EMPTY: Self = Self {
        stack: &[],
        pending: &[],
        groups: &[],
        target_obj: 0,
        targets: &[],
    };

    pub(super) fn is_empty(self) -> bool {
        self.stack.is_empty()
            && self.pending.is_empty()
            && self.groups.is_empty()
            && self.targets.is_empty()
    }
}

/// Whether `ev` is a non-creation `ZoneMove` naming a live object.
#[inline]
fn is_object_move(ev: &Event) -> bool {
    ev.event_kind() == Some(K::ZoneMove) && ev.cause != zone::Cause::Create as u8 && ev.a != 0
}

/// Whether `ev` removes an object from its zone as a resolving target
/// departure: a non-creation `ZoneMove` or a `PopStack` removing a stack
/// ability (CR 608.2h, 701.6a, 113.7).
#[inline]
pub(super) fn is_target_departure(ev: &Event) -> bool {
    is_object_move(ev) || (ev.event_kind() == Some(K::PopStack) && ev.a != 0)
}

/// The tag words of a `choices` run that holds no source-LKI snapshot yet (an
/// event-group word, a modal trigger's mode word, or both; CR 603.3c, 700.2a).
fn tag_words(choices: &[u32], choice_at: u16) -> Option<&[u32]> {
    let (first, count) = stack_word::run(choice_at)?;
    if count > MAX_TAG_WORDS {
        return None;
    }
    choices.get(first..first + count)
}

/// Whether a `choices` run holds no source-LKI snapshot yet: no run at all, or
/// one holding only tag words.
fn awaits_snap(choice_at: u16) -> bool {
    stack_word::run(choice_at).is_none_or(|(_, count)| count <= MAX_TAG_WORDS)
}

/// Whether `slot` on the stack is an ability awaiting LKI capture for `src`.
fn awaits_lki(s: &gx_state::store::d01_store_identity_zones::Slot, src: u32) -> bool {
    s.stack_source == src
        && awaits_snap(s.choice_at)
        && (s.cast_flags & push_ability::ACTIVATED != 0
            || s.cast_flags & push_ability::LKI_MASK == 0)
}

/// Whether any stack ability or live pending trigger names a source that a
/// `ZoneMove` in `rows` is about to move and does not yet hold source LKI, or
/// the batch moves or pops a target of the resolving object (CR 113.7a, 608.2h).
#[inline]
pub(super) fn watching<G: EmitStore + ?Sized>(g: &mut G, rows: &[Event]) -> bool {
    let mut has_move = false;
    let mut has_pop = false;
    for ev in rows {
        if is_object_move(ev) {
            has_move = true;
            break;
        }
        if ev.event_kind() == Some(K::PopStack) && ev.a != 0 {
            has_pop = true;
        }
    }
    if has_move && source_watching(g, rows) {
        return true;
    }
    if has_move || has_pop {
        return target_watching(g, rows);
    }
    false
}

/// [`watching`]'s source and event-group half: a stack ability or live pending
/// trigger whose source or live event-group member is moved by the batch.
fn source_watching<G: EmitStore + ?Sized>(g: &mut G, rows: &[Event]) -> bool {
    let r = g.regions();
    let stack = zone::segment(r.order, r.zones, r.index, zone::stack(r.n));
    let pending_any = has_pending(r.pending.len(), r.pending_free);
    if stack.is_empty() && !pending_any {
        return false;
    }
    let mut stack_has_ability = false;
    let mut stack_has_group = false;
    for &slot in stack {
        let Some(s) = r.slots.get(usize::from(slot)) else {
            continue;
        };
        if s.stack_source == 0 {
            continue;
        }
        if awaits_snap(s.choice_at) {
            stack_has_ability = true;
        }
        if s.choice_at != 0 {
            stack_has_group = true;
        }
    }
    if (stack_has_ability || pending_any)
        && rows.iter().any(|ev| {
            is_object_move(ev)
                && ((stack_has_ability
                    && stack.iter().any(|&slot| {
                        r.slots
                            .get(usize::from(slot))
                            .is_some_and(|s| awaits_lki(s, ev.a))
                    }))
                    || (pending_any && pending_awaits_lki(r.pending, r.pending_free, ev.a)))
        })
    {
        return true;
    }
    (stack_has_group || pending_any) && group::group_watching(&r, stack, pending_any, rows)
}

/// Packs a 48-byte `ChEntry` slice into 12 u32 words (zeroing the derived
/// dirty counters `gen`, `changed` so LKI bytes are canonical, then writing the
/// departing slot's `kicks` into `changed`; CR 702.33d) followed by the
/// pre-batch `attached` `host` word (`ObjRef::NONE` when unattached; CR 113.7a,
/// 608.2h) and the departing slot's `facts` word as two u32 words (D-ARCH1;
/// the second is 0 for every fact this brief places).
fn pack_entry(raw: &[u8], kicks: u16, host: u32, facts: u64) -> [u32; SNAP_WORDS] {
    let mut bytes = [0u8; 48];
    bytes.copy_from_slice(raw);
    canon_chars(&mut bytes, kicks);
    let mut words = [0u32; SNAP_WORDS];
    let (chunks, _) = bytes.as_chunks::<4>();
    for (w, &chunk) in words.iter_mut().zip(chunks) {
        *w = u32::from_le_bytes(chunk);
    }
    words[WORDS] = host;
    words[WORDS + 1] = facts as u32;
    words[WORDS + 2] = (facts >> 32) as u32;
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
            .filter(|s| awaits_lki(s, src))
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
        let tags = tag_words(choices, ab.choice_at).unwrap_or(&[]);
        let mut keep = [0u32; MAX_TAG_WORDS];
        keep.get_mut(..tags.len())
            .ok_or(ReplError::Staging)?
            .copy_from_slice(tags);
        *dst = Snap {
            stack_obj,
            words,
            tags: keep,
            tag_len: tags.len(),
        };
        *n += 1;
    }
    Ok(())
}

/// Resolved pre-batch `attached` host of `slot`, or `ObjRef::NONE`.
fn live_host(
    slots: &[gx_state::store::d01_store_identity_zones::Slot],
    slot: &gx_state::store::d01_store_identity_zones::Slot,
) -> u32 {
    if slot.attached != ObjRef::NONE.to_u32()
        && gx_state::store::resolve(slots, ObjRef::from_u32(slot.attached)).is_some()
    {
        slot.attached
    } else {
        ObjRef::NONE.to_u32()
    }
}

/// Captures pre-batch `ChEntry` and `Lki` snapshots for every stack ability,
/// live pending trigger, live event-group member, and resolving target whose
/// object is moved by `rows`, then invokes `f` with the collected slices. Kept
/// `#[cold]` and `#[inline(never)]` so the normal path pays zero stack space.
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
    let (mut snaps, mut n) = ([Snap::ZERO; MAX_SNAPS], 0usize);
    let (mut pending_snaps, mut pn) = ([PendingSnap::ZERO; MAX_SNAPS], 0usize);
    let (mut group_snaps, mut gn) = ([GroupSnap::ZERO; MAX_GROUP_SNAPS], 0usize);
    let (mut target_snaps, mut tn) = ([TargetSnap::ZERO; MAX_TARGETS], 0usize);
    let tail = target::target_tail(g);
    {
        let v = d.view();
        let r = g.regions();
        let stack = zone::segment(r.order, r.zones, r.index, zone::stack(r.n));
        let pending_any = has_pending(r.pending.len(), r.pending_free);
        let group_any = group::has_any_group(&r, stack, pending_any);
        let capture_ctl = pending_any || tail.is_some() || group_any;
        for ev in rows {
            let is_move = is_object_move(ev);
            if !is_move && !(tail.is_some() && is_target_departure(ev)) {
                continue;
            }
            let Some(src_si) = gx_state::store::resolve(r.slots, ObjRef::from_u32(ev.a)) else {
                continue;
            };
            let Some(src_slot) = r.slots.get(usize::from(src_si)) else {
                continue;
            };
            let Some(raw) = v
                .chars
                .get(48 * usize::from(src_si)..48 * usize::from(src_si) + 48)
            else {
                continue;
            };
            let host = live_host(r.slots, src_slot);
            let ctl = if capture_ctl {
                chars::get(&v, usize::from(src_si))
                    .map_or(src_slot.controller(), |ch| ch.controller())
            } else {
                0
            };
            let packed = target::Packed {
                si: src_si,
                slot: src_slot,
                raw,
                host,
                ctl,
                facts: r.facts.get(usize::from(src_si)).copied().unwrap_or(0),
            };
            if is_move && !stack.is_empty() {
                let words = pack_entry(raw, slot_kicks(src_slot), host, packed.facts);
                record_for(r.slots, r.choices, stack, ev.a, words, &mut snaps, &mut n)?;
            }
            if is_move && pending_any && pending_awaits_lki(r.pending, r.pending_free, ev.a) {
                let (lki_words, facts) =
                    pack_pending_lki(ev, src_si, src_slot, raw, host, ctl, packed.facts);
                record_pending(
                    r.pending,
                    r.pending_free,
                    ev.a,
                    lki_words,
                    facts,
                    &mut pending_snaps,
                    &mut pn,
                )?;
            }
            if is_move && group_any {
                group::record_group(
                    &r,
                    stack,
                    pending_any,
                    ev,
                    &packed,
                    &mut group_snaps,
                    &mut gn,
                )?;
            }
            if let Some(t) = tail.as_ref() {
                target::record(ev, packed, t, &mut target_snaps, &mut tn);
            }
        }
    }
    let collected = Snaps {
        stack: snaps.get(..n).unwrap_or(&[]),
        pending: pending_snaps.get(..pn).unwrap_or(&[]),
        groups: group_snaps.get(..gn).unwrap_or(&[]),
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
        let total = SNAP_WORDS + snap.tag_len;
        if snap.tag_len > 0 {
            // The run's tag words move past the snapshot, so the run that holds
            // them is released first: `StackWord` rewrites a run of one count.
            let rel = stack_word::c(stack_word::CHOICES, 0, 1) | stack_word::RELEASE;
            let ev = Event::new(K::StackWord, batch)
                .with_a(snap.stack_obj)
                .with_c(rel);
            emit::<J, L, G>(g, d, log, &ev, &[]).map_err(|err| ActError::Emit { row: 0, err })?;
        }
        let words = snap
            .words
            .iter()
            .copied()
            .chain(snap.tags.iter().copied().take(snap.tag_len));
        for (i, w) in words.enumerate() {
            let c = stack_word::c(stack_word::CHOICES, i as u8, total as u8);
            let ev = Event::new(K::StackWord, batch)
                .with_a(snap.stack_obj)
                .with_b(w)
                .with_c(c);
            emit::<J, L, G>(g, d, log, &ev, &[]).map_err(|err| ActError::Emit { row: 0, err })?;
        }
    }
    emit_pending_snaps::<J, L, G>(g, d, log, snaps.pending, batch)?;
    group::emit_group_snaps::<J, L, G>(g, d, log, snaps.groups, batch)?;
    target::emit_target_snaps::<J, L, G>(g, d, log, snaps.target_obj, snaps.targets, batch)
}
