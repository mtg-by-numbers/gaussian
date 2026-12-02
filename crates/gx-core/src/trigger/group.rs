//! Event-group collection and `TriggerPend` staging for "one or more" batch
//! triggers (CR 603.2c, 603.10a, 608.2h).

use super::{Before, Match, Matches, TrigError, is_free, lki_image, slot_of};
use gx_state::event::emit::{
    TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words, pend as pbit, pending_to_bytes,
};
use gx_state::event::{EmitStore, Event, EventKind as K, emit, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::d08_triggers::{Pending, TrigEntry};
use gx_view::derive::{Buffer, Source};
use gx_view::trig_index::{ABILITY_RECORD, TrigIndex, flags};

/// Bit 7 of `Match.ctl`: this match is a continuation member of an earlier
/// `BATCH` match for the same entry in the same phase (`0` bytes added to
/// `Matches`).
pub(super) const BATCH_CONT: u8 = 0x80;

/// Maximum staged words for a grouped `TriggerPend`: record + subject/source
/// LKI + count + 32 member ObjRefs + 32 member LKI images.
pub(super) const MAX_GROUP_WORDS: usize =
    TRIG_RECORD_WORDS + 2 * TRIG_LKI_WORDS + 1 + stack_word::MAX_RUN * (2 + TRIG_LKI_WORDS);

/// Counts members already recorded in `m` for batch entry `entry` and reports
/// whether `subject` is already among them.
pub(super) fn count_in(m: &Matches, entry: u16, subject: u32) -> (usize, bool) {
    let mut n = 0usize;
    let mut seen = false;
    for x in m.as_slice() {
        if x.entry == entry && x.subject != 0 {
            n += 1;
            if x.subject == subject {
                seen = true;
            }
        }
    }
    (n, seen)
}

/// Collects up to `stack_word::MAX_RUN` (32) distinct members for `leader` and
/// its continuations in `m`. Beyond 32 distinct objects in one batch, members
/// past the 32nd are dropped rather than stalling the batch.
fn collect_members(m: &Matches, leader: usize) -> ([(u32, u8); stack_word::MAX_RUN], usize) {
    let slice = m.as_slice();
    let mut members = [(0u32, 0u8); stack_word::MAX_RUN];
    let Some(&head) = slice.get(leader) else {
        return (members, 0);
    };
    let mut count = 0usize;
    for (idx, x) in slice.iter().enumerate().skip(leader) {
        let is_head = idx == leader;
        let is_cont = !is_head && x.ctl & BATCH_CONT != 0 && x.entry == head.entry;
        if (!is_head && !is_cont) || x.subject == 0 {
            continue;
        }
        if members.iter().take(count).any(|&(s, _)| s == x.subject) {
            continue;
        }
        let Some(dst) = members.get_mut(count) else {
            break;
        };
        *dst = (x.subject, x.from);
        count += 1;
    }
    (members, count)
}

fn stage_head_lki<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    p: &Pending,
    head: Match,
    before: Before<'_>,
    w: &mut [u16],
) -> (usize, u8) {
    let moved = |g: &mut G, r: u32| r != 0 && slot_of(g, r).is_none();
    let mut at = TRIG_RECORD_WORDS;
    let mut cause = pbit::GROUP;
    let mut source_done = false;
    if p.subject == head.subject && moved(g, p.subject) {
        let img = lki_image(g, d, p.subject, head.from, before);
        if let Some(dst) = w.get_mut(at..) {
            bytes_to_words(&img, dst);
        }
        at += TRIG_LKI_WORDS;
        cause |= pbit::SUBJECT_LKI;
        if p.source == p.subject {
            cause |= pbit::SOURCE_IS_SUBJECT;
            source_done = true;
        }
    }
    if !source_done && p.ability & ABILITY_RECORD == 0 && moved(g, p.source) {
        let bf = gx_state::zone::battlefield(g.regions().n);
        let img = lki_image(g, d, p.source, bf, before);
        if let Some(dst) = w.get_mut(at..) {
            bytes_to_words(&img, dst);
        }
        at += TRIG_LKI_WORDS;
        cause |= pbit::SOURCE_LKI;
    }
    (at, cause)
}

/// Cold path of `trigger::pend` for a `BATCH` trigger with at least one object
/// subject: collects the leader and continuation matches for `x.entry`, stages
/// the pending record, optional subject/source LKI, member `ObjRef`s, and
/// (when members departed) their pre-batch LKI images, and emits one
/// `TriggerPend`.
#[cold]
#[inline(never)]
pub(super) fn emit_grouped<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    (rows, hosts, batch): (&[Event], &[u32], u16),
    (m, leader): (&Matches, usize),
    p: &Pending,
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    let Some(&head) = m.as_slice().get(leader) else {
        return Ok(());
    };
    let (members, count) = collect_members(m, leader);
    if count == 0 {
        return Ok(());
    }
    let mut w = [0u16; MAX_GROUP_WORDS];
    bytes_to_words(&pending_to_bytes(p), &mut w);
    let (mut at, mut cause) = stage_head_lki(g, &*d, p, head, (m, rows, hosts), &mut w);
    let has_lki = members
        .iter()
        .take(count)
        .any(|&(s, _)| s != 0 && slot_of(g, s).is_none());
    if let Some(dst) = w.get_mut(at) {
        *dst = count as u16;
    }
    at += 1;
    for &(subj, _) in members.iter().take(count) {
        if let Some(dst) = w.get_mut(at..at + 2)
            && let [lo, hi] = dst
        {
            *lo = subj as u16;
            *hi = (subj >> 16) as u16;
        }
        at += 2;
    }
    if has_lki {
        cause |= pbit::GROUP_LKI;
        for &(subj, from) in members.iter().take(count) {
            // Still-live members in a mixed group stage a zero image (`old == 0`)
            // so `fold_trigger_pend_group` keeps their live ObjRef with no LKI row.
            let img = if slot_of(g, subj).is_none() {
                lki_image(g, &*d, subj, from, (m, rows, hosts))
            } else {
                [0u8; TRIG_LKI_WORDS * 2]
            };
            if let Some(dst) = w.get_mut(at..) {
                bytes_to_words(&img, dst);
            }
            at += TRIG_LKI_WORDS;
        }
    }
    let ev = Event::new(K::TriggerPend, batch).with_cause(cause);
    emit::<J, L, G>(g, d, log, &ev, w.get(..at).unwrap_or(&[]))?;
    Ok(())
}

/// Appends a continuation member for a `GROUP` batch entry that already has a
/// leader in `m`, deduplicating by `subject` and capping at 32 distinct members
/// without stalling.
pub(super) fn append_continuation(
    m: &mut Matches,
    entry: u16,
    row: u16,
    from: u8,
    ctl: u8,
    subject: u32,
) -> Result<(), TrigError> {
    if subject == 0 {
        return Ok(());
    }
    let (n, seen) = count_in(m, entry, subject);
    if seen || n >= stack_word::MAX_RUN {
        return Ok(());
    }
    m.push(Match {
        entry,
        row,
        from,
        ctl: ctl | BATCH_CONT,
        subject,
    })
}

/// Whether the pending area already holds (source, ability) for this batch.
pub(super) fn batch_in_pending<G: EmitStore + ?Sized>(
    g: &mut G,
    e: &TrigEntry,
    batch: u16,
) -> bool {
    let r = g.regions();
    r.pending.iter().enumerate().any(|(i, p)| {
        !is_free(r.pending_free, i)
            && p.source == e.source
            && p.ability == e.ability
            && p.batch == batch
    })
}

/// Whether `m` already holds (source, ability) in this phase. Two delayed
/// records of one source and routine are two abilities (CR 603.7), told apart
/// by their record row.
pub(super) fn batch_in_matches(idx: &TrigIndex<'_>, e: &TrigEntry, m: &Matches) -> bool {
    m.as_slice().iter().any(|x| {
        let o = idx.entry(x.entry as usize);
        o.source == e.source
            && o.ability == e.ability
            && (e.flags & flags::DELAYED == 0 || o.row == e.row)
    })
}

/// One entry's verdict in a matching phase.
pub(super) enum EntryMatch {
    None,
    Leader(u8),
    GroupMember(u8),
}
