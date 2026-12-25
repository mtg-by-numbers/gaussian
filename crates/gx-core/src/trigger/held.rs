//! Held-object sets owned by a delayed trigger record (CR 603.7c, 400.7,
//! 608.2b, 800.4a).
//!
//! Design: [08-triggers.md](../../../docs/hld/08-triggers.md) ("Delayed triggers").
//!
//! A delayed trigger created with `gx_prog::delayed::HELD` owns up to
//! [`stack_word::MAX_GROUP`] (320) live objects in the store's links pool: one
//! `LinkSet` row per member with `owner = member`, `link = link::HELD_ID`,
//! `value = delayed_row`, written in the `DelayedAdd` batch. Each resolution
//! gets its own delayed row and owns its own link rows, so two pending
//! triggers of one source never share objects.
//!
//! When the record fires, [`pend`] reads only the rows keyed to its row whose
//! `owner` still resolves to the same object (CR 400.7) and carries them on
//! `TriggerPend` as a live event group without LKI images (a member that later
//! departs fails any filtered read). When the record ends (fire-once, turn
//! expiry or controller departure), [`end_rows`] stages `LinkClear` for every
//! held row of that record in the same batch. No allocation.

use gx_state::event::emit::{LINK_BY_VALUE, TRIG_LKI_WORDS, TRIG_RECORD_WORDS, pend as pbit};
use gx_state::event::{EmitStore, Event, EventKind as K, emit, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::d08_triggers::{Pending, TrigEntry};
use gx_state::store::{self, ObjRef};
use gx_view::derive::{Buffer, Source};
use gx_view::trig_index::flags;

use super::group::{MAX_GROUP_WORDS, RUN_WORDS, group_full, keeps_32};
use super::{Before, TrigError, is_free, link, stage};

/// Whether `e` is a delayed trigger entry whose record owns a held-object set
/// (`link::HELD`, CR 603.7c).
#[inline]
pub(super) fn is_held<G: Source + ?Sized>(g: &G, e: &TrigEntry) -> bool {
    e.flags & flags::DELAYED != 0
        && g.facts()
            .delayed
            .get(e.row as usize)
            .is_some_and(|d| d.flags & link::HELD != 0)
}

/// Writes one `LinkSet` row per member in `members` for delayed record `row`
/// in `batch` (CR 603.7c). Uses [`LINK_BY_VALUE`] so two delayed records can
/// hold the same live object independently.
pub(crate) fn set_rows<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    (members, row, batch): (&[u32], u16, u16),
) -> Result<(), TrigError> {
    let b = u32::from(link::HELD_ID) | u32::from(row) << 16;
    for &member in members {
        let ev = Event::new(K::LinkSet, batch)
            .with_a(member)
            .with_b(b)
            .with_cause(LINK_BY_VALUE);
        emit::<J, L, G>(g, d, log, &ev, &[])?;
    }
    Ok(())
}

/// Collects the live objects held by delayed record `row` into a fixed buffer; none for
/// more than `N`.
fn collect<G: EmitStore + ?Sized, const N: usize>(
    g: &mut G,
    row: u16,
    source: u32,
) -> Option<([u32; N], usize)> {
    let mut members = [0u32; N];
    let mut count = 0usize;
    let r = g.regions();
    if crate::control::step::none_used(r.links_free, r.links.len()) {
        return Some((members, 0));
    }
    // Engine point (CR 603.7c): carry every held row whose delayed record has
    // the same source, not only this record's own row.
    let by_source = gx_state::mutant::on("held-by-source");
    // Engine point (CR 400.7): keep held objects that are no longer the same object.
    let keep_departed = gx_state::mutant::on("held-departed-kept");
    let follows_card = gx_state::mutant::on("delayed-hold-follows-card");
    for i in crate::marks::used_rows(r.links_free, r.links.len()) {
        let Some(rec) = r.links.get(i) else {
            continue;
        };
        if rec.link != link::HELD_ID {
            continue;
        }
        let mine = rec.value == row
            || (by_source
                && !is_free(r.delayed_free, usize::from(rec.value))
                && r.delayed
                    .get(usize::from(rec.value))
                    .is_some_and(|d| d.source == source));
        if !mine {
            continue;
        }
        let mut obj = ObjRef::from_u32(rec.owner);
        if obj.incarnation == 0 {
            continue;
        }
        // Engine point (CR 400.7, 603.7c): the trigger finds the card in
        // whatever zone it is in now, the slot's present object.
        if follows_card && let Some(slot) = r.slots.get(obj.slot as usize) {
            obj.incarnation = slot.incarnation;
        }
        if !keep_departed && store::resolve(r.slots, obj).is_none() {
            continue;
        }
        let owner = obj.to_u32();
        if members.iter().take(count).any(|&prev| prev == owner) {
            continue;
        }
        if keeps_32(count) {
            break;
        }
        *members.get_mut(count)? = owner;
        count += 1;
    }
    Some((members, count))
}

/// `TriggerPend` of a [`link::HELD`] delayed record (CR 603.7c, 400.7):
/// carries its live held members as a live event group (no LKI images) when
/// non-empty, or a plain `TriggerPend` when zero members remain so the body
/// reads an empty group.
#[cold]
#[inline(never)]
pub(super) fn pend<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    rec: (&Pending, u16, u16),
    of: (u8, u32, bool, Before<'_>),
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    const RUN: usize = stack_word::MAX_RUN;
    const GROUP: usize = stack_word::MAX_GROUP;
    if pend_sized::<J, L, G, RUN, RUN_WORDS>(g, d, log, rec, of)?
        || pend_sized::<J, L, G, GROUP, MAX_GROUP_WORDS>(g, d, log, rec, of)?
    {
        return Ok(());
    }
    Err(group_full())
}

/// [`pend`] for a set of at most `N` live objects, `W` staged words; `false`, with nothing
/// done, for a larger one.
#[inline(never)]
fn pend_sized<
    J: Journal,
    L: FullLog + ?Sized,
    G: EmitStore + Source + ?Sized,
    const N: usize,
    const W: usize,
>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    (p, row, batch): (&Pending, u16, u16),
    (from, event_subject, live_unattach, before): (u8, u32, bool, Before<'_>),
) -> Result<bool, TrigError>
where
    G::Derived: Buffer,
{
    let Some((members, count)) = collect::<G, N>(g, row, p.source) else {
        return Ok(false);
    };
    let s = stage(g, &*d, p, (from, event_subject, live_unattach), before);
    if count == 0 {
        let ev = s.event(batch);
        emit::<J, L, G>(g, d, log, &ev, &s.w)?;
        return Ok(true);
    }
    let images = usize::from(s.cause & pbit::SUBJECT_LKI != 0)
        + usize::from(s.cause & pbit::SOURCE_LKI != 0);
    let facts = usize::from(s.cause & pbit::SUBJECT_FACTS != 0)
        + usize::from(s.cause & pbit::SOURCE_FACTS != 0);
    let mut w = [0u16; W];
    let at = TRIG_RECORD_WORDS + images * TRIG_LKI_WORDS + facts * gx_state::facts::WORDS;
    if let (Some(dst), Some(src)) = (w.get_mut(..at), s.w.get(..at)) {
        dst.copy_from_slice(src);
    }
    let end = at + 1 + 2 * count;
    let dst = w.get_mut(at..end).ok_or(TrigError::Full)?;
    if let Some(first) = dst.first_mut() {
        *first = count as u16;
    }
    for (k, &m) in members.iter().take(count).enumerate() {
        if let Some(pair) = dst.get_mut(1 + 2 * k..3 + 2 * k)
            && let [lo, hi] = pair
        {
            *lo = m as u16;
            *hi = (m >> 16) as u16;
        }
    }
    let ev = s.event(batch).with_cause(s.cause | pbit::GROUP);
    let used = w.get(..end).ok_or(TrigError::Full)?;
    emit::<J, L, G>(g, d, log, &ev, used)?;
    Ok(true)
}

/// Calls `push` with a `LinkClear` event for every held link row owned by
/// delayed record `row` (CR 603.7c, 800.4a). Call beside every `DelayedEnd`
/// of a [`link::HELD`] record (fire-once, turn expiry, seat departure).
pub(crate) fn end_rows<E>(
    links: &[LinkedAbilityRecord],
    links_free: &[u32],
    row: u16,
    mut push: impl FnMut(Event) -> Result<(), E>,
) -> Result<(), E> {
    // Engine point (CR 603.7c, 800.4a): held link rows are not cleared when
    // their delayed record ends.
    if gx_state::mutant::on("held-rows-kept")
        || crate::control::step::none_used(links_free, links.len())
    {
        return Ok(());
    }
    for i in crate::marks::used_rows(links_free, links.len()) {
        if links
            .get(i)
            .is_some_and(|rec| rec.link == link::HELD_ID && rec.value == row)
        {
            push(Event::new(K::LinkClear, 0).with_c(i as u32))?;
        }
    }
    Ok(())
}

/// Emits `LinkClear` in `batch` for every held link row of delayed record
/// `row` (fire-once `DelayedEnd` in `trigger::pend`).
#[cold]
#[inline(never)]
pub(super) fn clear_rows<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    row: u16,
    batch: u16,
) -> Result<(), TrigError> {
    loop {
        let mut rows = [0u32; stack_word::MAX_RUN];
        let mut len = 0usize;
        {
            let r = g.regions();
            let _ = end_rows(r.links, r.links_free, row, |ev| {
                if let Some(dst) = rows.get_mut(len) {
                    *dst = ev.c();
                    len += 1;
                }
                Ok::<(), ()>(())
            });
        }
        if len == 0 {
            return Ok(());
        }
        for &i in rows.iter().take(len) {
            let clear = Event::new(K::LinkClear, batch).with_c(i);
            emit::<J, L, G>(g, d, log, &clear, &[])?;
        }
        if len < rows.len() {
            return Ok(());
        }
    }
}
