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
//! departs fails any filtered read). Behind them it lists the tokens of the set that are gone and
//! still remembered (`act::gone_token`): the ability is about them no more, but a choice of a source
//! of damage may take one (CR 609.7a). Only that choice reads them; [`group_run`] leaves them out. When the record ends (fire-once, turn
//! expiry or controller departure), [`end_rows`] stages `LinkClear` for every
//! held row of that record in the same batch. No allocation.
//!
//! A record may keep one object that was gone before the record was made, as its last-known row
//! (`Delayed.named_lki`, `gx_prog::delayed::KEEP`; CR 608.2h). [`pend_kept`] hands that row on as the
//! group's one member; the record's own reference goes with `DelayedEnd`.

use gx_state::event::emit::{
    LINK_BY_VALUE, NO_LKI, TRIG_LKI_WORDS, TRIG_RECORD_WORDS, lki_row_facts, lki_to_bytes,
    pend as pbit, pflag,
};
use gx_state::event::{EmitStore, Event, EventKind as K, emit, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::d08_triggers::{Pending, TrigEntry};
use gx_state::store::{self, ObjRef};
use gx_view::derive::{Buffer, Source};
use gx_view::trig_index::flags;

use crate::marks::link::{BLOCKED_PAIR, GONE_CARD};

use super::group::{MAX_GROUP_WORDS, RUN_WORDS, group_full, keeps_32};
use super::image::put_image;
use super::{Before, TrigError, is_free, kept, link, stage};

/// Whether `e` is a delayed trigger entry whose record owns a held-object set (`link::HELD`, CR
/// 603.7c). The return of a set exiled until its source leaves is a one-shot effect of its own,
/// never a stack object (CR 610.3, 610.3d; `control::trigger::until`): its row `p` says so, and
/// names no subject, for it is about its group's members.
#[inline]
pub(super) fn is_held<G: Source + ?Sized>(g: &G, e: &TrigEntry, p: &mut Pending) -> bool {
    if e.flags & flags::DELAYED == 0 {
        return false;
    }
    let row = g.facts().delayed.get(e.row as usize);
    let Some(d) = row.filter(|d| d.flags & link::HELD != 0) else {
        return false;
    };
    // Engine point (CR 610.3): it waits as a triggered ability instead.
    if link::returns_alone(d) && !gx_state::mutant::on("held-return-is-a-trigger") {
        p.flags |= pflag::ONE_SHOT;
        p.subject = 0;
    }
    true
}

/// Whether the delayed record of entry `e` still holds something (`cond::HOLDS`, CR 603.4, 603.7c).
#[cold]
#[inline(never)]
pub(super) fn still<G: EmitStore + ?Sized>(g: &mut G, e: &TrigEntry) -> bool {
    // Engine point (CR 603.4): wrong, the "if" is not asked as the event occurs.
    gx_state::mutant::on("held-if-asked-on-resolution-only")
        || e.flags & flags::DELAYED != 0 && any_left(g, e.row)
}

/// Whether an object that delayed record `row` holds is still the object it was (CR 400.7).
pub(crate) fn any_left<G: EmitStore + ?Sized>(g: &mut G, row: u16) -> bool {
    let r = g.regions();
    !crate::control::step::none_used(r.links_free, r.links.len())
        && crate::marks::used_rows(r.links_free, r.links.len())
            .filter_map(|i| r.links.get(i))
            .any(|l| {
                l.link == link::HELD_ID
                    && l.value == row
                    && store::resolve(r.slots, ObjRef::from_u32(l.owner)).is_some()
            })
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

/// The last entry of a group that lists objects that are gone behind its members: this bit pattern of
/// the slot, which no slot number reaches, with how many they are.
const GONE_TAIL: u16 = 0xF000;

/// The members of the event group at `at`: its run of the `targets` pool without the objects that are
/// gone and listed behind them ([`gone`]). `None` for a group with no member.
///
/// Cost: one read of the last entry.
pub(crate) fn group_run(targets: &[ObjRef], at: u16) -> Option<(usize, usize)> {
    let (first, n) = stack_word::run(at)?;
    let last = targets.get(first..first.checked_add(n)?)?.last()?;
    let tail = last.slot & GONE_TAIL == GONE_TAIL
        && last.incarnation == u16::MAX
        // Engine point (CR 603.7c, 400.7): wrong, the ability is about them too.
        && !gx_state::mutant::on("fired-trigger-counts-a-gone-token");
    let gone = if tail {
        usize::from(last.slot & !GONE_TAIL) + 1
    } else {
        0
    };
    n.checked_sub(gone).filter(|&n| n > 0).map(|n| (first, n))
}

/// Where the event group at `at` names its object, for a filter that asks what that object did: its first
/// member, and with no member left the first object that is gone (CR 608.2i, `departed`).
pub(crate) fn group_object(targets: &[ObjRef], at: u16, departed: bool) -> Option<usize> {
    group_run(targets, at)
        .or_else(|| stack_word::run(at).filter(|_| departed))
        .map(|(first, _)| first)
}

/// Adds to the `count` members in `list` the objects that delayed record `row` holds, that are gone and
/// that a choice of a source of damage may still take (`marks::link::GONE_CARD` for a token/copy, or a
/// non-token card still in a zone; CR 609.7a) or that blocked or were blocked
/// (`marks::link::BLOCKED_PAIR`; CR 608.2i), and the entry that tells them from the members.
/// Returns how many entries the list has then, `None` for more than it can hold.
///
/// None are added where the pools have little room: with them there is still a free run for the targets
/// and one for the choices of a whole spell.
fn gone<G: EmitStore + ?Sized>(
    g: &mut G,
    row: u16,
    list: &mut [u32],
    count: usize,
    source_pick: bool,
) -> Option<usize> {
    let r = g.regions();
    let rows =
        || crate::marks::used_rows(r.links_free, r.links.len()).filter_map(|i| r.links.get(i));
    // Engine point (CR 609.7a): wrong, a token that was gone before the trigger fired is forgotten then.
    let forgets = gx_state::mutant::on("source-pick-forgets-a-token-once-its-trigger-fires");
    // Engine point (CR 609.7a): wrong, a non-token card that was gone before the trigger fired is forgotten then.
    let forgets_card = gx_state::mutant::on("source-pick-forgets-a-card-once-its-trigger-fires");
    let forgets_blocker = gx_state::mutant::on("gone-blocker-is-forgotten");
    let fought = |l: &LinkedAbilityRecord| {
        (BLOCKED_PAIR.0..=BLOCKED_PAIR.1).contains(&l.link)
            // Engine point (CR 608.2i): wrong, what one that is gone blocked is forgotten with it.
            && !forgets_blocker
    };
    let keep_cards = source_pick && !forgets_card && !forgets_blocker;
    if !keep_cards && !rows().any(|l| l.link == GONE_CARD && !forgets || fought(l)) {
        return Some(count);
    }
    let mut n = count;
    for l in rows().filter(|l| l.link == link::HELD_ID && l.value == row) {
        if store::resolve(r.slots, ObjRef::from_u32(l.owner)).is_some()
            || list.iter().take(n).any(|&prev| prev == l.owner)
        {
            continue;
        }
        let known = (keep_cards && is_card_slot(r.slots, l.owner))
            || rows().any(|x| {
                x.link == GONE_CARD && !forgets && x.owner == l.owner
                    || fought(x) && (x.owner == l.owner || x.value == link::tag(l.owner))
            });
        if known {
            *list.get_mut(n)? = l.owner;
            n += 1;
        }
    }
    if n == count {
        return Some(count);
    }
    let tail = ObjRef {
        slot: GONE_TAIL | (n - count) as u16,
        incarnation: u16::MAX,
    };
    *list.get_mut(n)? = tail.to_u32();
    n += 1;
    let aligned = if n > stack_word::MAX_RUN {
        stack_word::LONG_STEP
    } else {
        0
    };
    let room = has_run(
        r.targets_free,
        r.targets.len(),
        n + aligned + stack_word::MAX_RUN,
    ) && has_run(r.choices_free, r.choices.len(), 1 + stack_word::MAX_RUN);
    Some(if room { n } else { count })
}

/// Whether `raw`'s slot still holds a non-token card in some zone (CR 400.7, 609.7a).
fn is_card_slot(slots: &[gx_state::store::d01_store_identity_zones::Slot], raw: u32) -> bool {
    use gx_state::zone::{self, status};
    let o = ObjRef::from_u32(raw);
    slots.get(usize::from(o.slot)).is_some_and(|s| {
        s.zone != zone::NONE
            && s.stack_source == 0
            && s.status & (status::TOKEN | status::COPY) == 0
    })
}

/// Whether `n` entries in a row are free in a pool of `len` entries (set bit = free).
fn has_run(free: &[u32], len: usize, n: usize) -> bool {
    let mut run = 0;
    (0..len).any(|i| {
        run = if is_free(free, i) { run + 1 } else { 0 };
        run >= n
    })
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
    if let Some(l) = kept(g, rec.1) {
        return pend_kept::<J, L, G>(g, d, log, rec, of, &l);
    }
    if pend_sized::<J, L, G, RUN, RUN_WORDS>(g, d, log, rec, of)?
        || pend_sized::<J, L, G, GROUP, MAX_GROUP_WORDS>(g, d, log, rec, of)?
    {
        return Ok(());
    }
    Err(group_full())
}

/// The last-known row delayed record `row` keeps, and its facts word (CR 608.2h).
fn kept<G: EmitStore + ?Sized>(g: &mut G, row: u16) -> Option<(Lki, u64)> {
    let r = g.regions();
    let d = r.delayed.get(usize::from(row))?;
    let at = d.named_lki;
    if at == NO_LKI || d.flags & link::KEPT == 0 {
        return None;
    }
    let l = r.lki.get(usize::from(at)).copied()?;
    Some((l, lki_row_facts(&l, r.lki_spill).unwrap_or(0)))
}

/// The last-known image and the facts word of the source of `p`, which has left, when `p` is a delayed
/// trigger and a record of that source keeps them (CR 603.7d, 608.2h; `act::delayed_source`).
#[cold]
#[inline(never)]
pub(super) fn kept_source<G: EmitStore + ?Sized>(
    g: &mut G,
    p: &Pending,
) -> Option<([u8; Lki::SIZE], u64)> {
    if p.flags & pflag::DELAYED == 0 {
        return None;
    }
    // Engine point (CR 608.2h): wrong, the source is not remembered.
    if gx_state::mutant::on("delayed-source-forgotten") {
        return None;
    }
    let r = g.regions();
    let at = r
        .delayed
        .iter()
        .enumerate()
        .find(|(i, d)| {
            d.source == p.source
                && d.named_lki != NO_LKI
                && d.flags & link::KEPT == 0
                && !is_free(r.delayed_free, *i)
        })?
        .1
        .named_lki;
    let l = r.lki.get(usize::from(at))?;
    Some((lki_to_bytes(l), lki_row_facts(l, r.lki_spill).unwrap_or(0)))
}

/// `TriggerPend` of a record that keeps the last-known row `l`: a group of that one object with
/// its image (CR 603.7c, 608.2h). A source that is the object is read from the same image.
#[cold]
#[inline(never)]
fn pend_kept<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    (p, _, batch): (&Pending, u16, u16),
    (from, event_subject, live_unattach, before): (u8, u32, bool, Before<'_>),
    (l, facts): &(Lki, u64),
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    const N: usize = TRIG_RECORD_WORDS + 3 * (TRIG_LKI_WORDS + gx_state::facts::WORDS) + 1 + 2;
    let img = lki_to_bytes(l);
    let s = stage(g, &*d, p, (from, event_subject, live_unattach), before);
    let mut cause = s.cause;
    let mut w = [0u16; N];
    let mut at = TRIG_RECORD_WORDS;
    let own =
        p.source == l.old && cause & (pbit::SOURCE_LKI | pbit::SUBJECT_LKI) == pbit::SOURCE_LKI;
    if own {
        cause &= !pbit::SOURCE_FACTS;
    }
    for (image, word) in [
        (pbit::SUBJECT_LKI, pbit::SUBJECT_FACTS),
        (pbit::SOURCE_LKI, pbit::SOURCE_FACTS),
    ] {
        at += if cause & image != 0 {
            TRIG_LKI_WORDS
        } else {
            0
        };
        at += if cause & word != 0 {
            gx_state::facts::WORDS
        } else {
            0
        };
    }
    if let (Some(dst), Some(src)) = (w.get_mut(..at), s.w.get(..at)) {
        dst.copy_from_slice(src);
    }
    if own {
        put_image(&mut w, TRIG_RECORD_WORDS, img, 0, 0);
    }
    if let Some([n, lo, hi]) = w.get_mut(at..at + 3) {
        (*n, *lo, *hi) = (1, l.old as u16, (l.old >> 16) as u16);
    }
    at += 3;
    let bit = put_image(&mut w, at, img, *facts, pbit::GROUP_FACTS);
    at += TRIG_LKI_WORDS + if bit != 0 { gx_state::facts::WORDS } else { 0 };
    let ev = s
        .event(batch)
        .with_cause(cause | bit | pbit::GROUP | pbit::GROUP_LKI);
    let used = w.get(..at).ok_or(TrigError::Full)?;
    kept::emit_pend::<J, L, G>(g, d, log, (ev, used), before.2, kept::own(p))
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
    let Some((mut members, live)) = collect::<G, N>(g, row, p.source) else {
        return Ok(false);
    };
    let count = if p.flags & pflag::ONE_SHOT != 0 {
        live
    } else {
        match gone(g, row, &mut members, live, before.0.source_pick) {
            Some(n) => n,
            None if N < stack_word::MAX_GROUP => return Ok(false),
            // A set that fills the largest group is about its members alone.
            None => live,
        }
    };
    let s = stage(g, &*d, p, (from, event_subject, live_unattach), before);
    if count == 0 {
        let ev = s.event(batch);
        kept::emit_pend::<J, L, G>(g, d, log, (ev, &s.w), before.2, kept::own(p))?;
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
    kept::emit_pend::<J, L, G>(g, d, log, (ev, used), before.2, kept::own(p))?;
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
