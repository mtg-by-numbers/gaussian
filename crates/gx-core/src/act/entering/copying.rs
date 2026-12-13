//! `gx-core::act::entering::copying`: "you may have it enter as a copy of a permanent on the
//! battlefield" (CR 614.1c, 614.12, 614.12a, 616.1c, 707.2, 707.5, 707.6).
//!
//! A face whose [`Entry::copies`](gx_prog::enter::Entry::copies) is set stages one
//! [`ENTRY_COPY_LINK`](crate::chosen::ENTRY_COPY_LINK) mark row after its move and nothing else of
//! its own entry: the question comes first, in the `Replace` frame's read-ahead stage, before any
//! other replacement runs (CR 616.1c). The chosen permanent is a choice, not a target. Only a
//! permanent already on the battlefield passes: neither the entering object nor one that enters
//! in the same batch.
//!
//! The answer is the chosen permanent's slot plus 1, or 0 for none. [`restage`] then takes the mark
//! out of the batch and stages the entry as the permanent would have it: the entry of the card and
//! face the chosen permanent's copiable values name (what that card does as it enters happens now,
//! and the printed card's entry does not; CR 614.12, 707.6), or the printed entry for none. With a
//! permanent chosen it also stages one layer-1a record in the same batch (`CeAdd` of
//! [`BUILTIN_ENTRY_COPY_ROUTINE`]), scoped to the object the move makes and lasting while it is on
//! the battlefield, so whatever watches the entry already sees the copied card (CR 603.6a, 614.12).
//! A copied card that itself may enter as a copy is asked again with a fresh mark (CR 707.5).
//! The copiable values are the chosen permanent's `chars` entry's `copy`: an earlier copy and its
//! exceptions are in it, counters, size effects and its choices are not (CR 707.2, 707.9b).
//!
//! Cost: nothing unless the program has an entry that may copy and a move enters with it.

use gx_prog::enter::{Entry, flags};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::d06_layers::CeRecord;
use gx_state::zone::{self, status};
use gx_view::ce::BUILTIN_ENTRY_COPY_ROUTINE;
use gx_view::ce::part::{copy_val, layer};
use gx_view::chars;
use gx_view::derive::{Buffer, Program, PullCx, Source, ViewId};

use super::{chosen, grant, insert, own};
use crate::chosen::ENTRY_COPY_LINK;
use crate::replace::{ReplError, Rows};

/// The staged mark of a move that may enter as a copy: asked before anything else.
pub(super) fn stage_mark(
    rows: &mut Rows<'_>,
    at: usize,
    (batch, me): (u16, u32),
) -> Result<usize, ReplError> {
    insert(rows, at, chosen::mark_row(batch, me, ENTRY_COPY_LINK))?;
    Ok(at + 1)
}

/// Wrong engine `entry-copy-after-the-triggers` is on (debug builds only).
fn late_record() -> bool {
    gx_state::mutant::on("entry-copy-after-the-triggers")
}

/// Wrong engine `entry-copy-takes-the-pump` is on (debug builds only).
fn pumped() -> bool {
    gx_state::mutant::on("entry-copy-takes-the-pump")
}

/// The bit of a mark's answer that says its entry is staged (only a wrong engine keeps the mark).
const STAGED: u16 = 0x8000;

/// Whether `ev` is a mark of this kind that its controller has answered and that is not staged.
fn answered(ev: &Event) -> bool {
    chosen::link_of(ev) == Some(ENTRY_COPY_LINK)
        && !chosen::pending(ev)
        && (ev.b >> 16) as u16 & STAGED == 0
}

/// The entry `e` of the card and face a copy value names, as it enters when it enters as that
/// card: its own entry, with its own "may enter as a copy" kept. That is a different ability from
/// the one just applied, so it is asked once more with a fresh mark (CR 614.5, 616.2, 707.5, 614.12).
fn copied_entry(prog: &dyn Program, v: u32) -> Entry {
    let face = copy_val::face(v);
    let mut e = own::active_entry(prog, copy_val::card(v), face).unwrap_or(Entry::NONE);
    if wrong_asks_once() {
        e.copy = gx_prog::spell::Cond::NONE;
    }
    e
}

/// Wrong engine `entry-copy-asks-once` is on (debug builds only): the copied card's own copy
/// condition is dropped, so what it copied is never asked again (CR 707.5).
fn wrong_asks_once() -> bool {
    gx_state::mutant::on("entry-copy-asks-once")
}

/// The entry a mark's answer starts from, without its copy condition, and whether it enters
/// tapped: the printed one, or, for a mark that asks again, the copied card's (CR 614.12, 707.5).
fn base_entry(prog: &dyn Program, printed: Entry, held: u32) -> (Entry, bool) {
    let mut e = match held {
        0 => printed,
        h => copied_entry(prog, h.wrapping_sub(1)),
    };
    let tapped = e.copies().is_some_and(|(_, t)| t);
    e.copy = gx_prog::spell::Cond::NONE;
    (e, tapped)
}

/// The fresh mark that asks again, holding the copied value `v` the entry has so far.
fn again_row(batch: u16, me: u32, v: u32) -> Event {
    chosen::mark_row(batch, me, ENTRY_COPY_LINK).with_c(carried(v))
}

/// The word a fresh mark carries for the value `v` the entry has so far (0: the printed entry).
const fn carried(v: u32) -> u32 {
    v.wrapping_add(1)
}

/// Stages the entry of every move whose "enter as a copy" mark is answered (the answers made at
/// the read-ahead stage, before phase 1), and the record of each copy. `pay` is the batch's
/// payload staging and the words of it in use. Nothing happens for a batch with no such mark.
pub(crate) fn restage<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    pay: (&mut [u16], usize),
) -> Result<(), ReplError>
where
    G::Derived: Buffer,
{
    let (staging, mut used) = pay;
    let mut i = 0;
    while i < rows.n {
        let mark = *rows.ev.get(i).ok_or(ReplError::Staging)?;
        if !answered(&mark) {
            i += 1;
            continue;
        }
        // Wrong engine `entry-copy-after-the-triggers`: the mark stays for the late record.
        let late = late_record() || pumped();
        if late {
            let b = mark.b | u32::from(STAGED) << 16;
            *rows.ev.get_mut(i).ok_or(ReplError::Staging)? = Event { b, ..mark };
        } else {
            rows.remove(i);
        }
        let Some(mi) = (0..i).rev().find(|&j| {
            rows.ev.get(j).is_some_and(|m| {
                m.event_kind() == Some(K::ZoneMove) && super::made_ref(m) == mark.a
            })
        }) else {
            continue;
        };
        let value = (mark.b >> 16) as u16;
        used = one(g, d, pcx, rows, mi, (value, mark.c(), staging, used))?;
        i = mi + 1;
    }
    Ok(())
}

/// A free record index no staged `CeAdd` row of `rows` already claims.
fn free_record<G: EmitStore + ?Sized>(g: &mut G, staged: &[Event]) -> Option<usize> {
    let r = g.regions();
    (0..r.ce.len()).find(|&k| {
        r.ce_free
            .get(k / 32)
            .is_some_and(|w| w & (1 << (k % 32)) != 0)
            && !staged
                .iter()
                .any(|e| e.event_kind() == Some(K::CeAdd) && e.c() as usize == k)
    })
}

/// The slot of the permanent a mark's answer `value` names, if it is still a phased-in permanent
/// on the battlefield.
fn chosen_slot<G: EmitStore + ?Sized>(g: &mut G, value: u16) -> Option<usize> {
    let si = usize::from(value.checked_sub(1)?);
    let r = g.regions();
    let s = r.slots.get(si)?;
    (s.zone == zone::battlefield(r.n) && s.status & status::PHASED_OUT == 0).then_some(si)
}

/// The record of an object `me` that is a copy: scoped to it, lasting while it is on the battlefield.
fn record(me: u32, ctl: u8, regs: [i16; 3], (routine, layer): (u16, u8)) -> CeRecord {
    let mut rec = CeRecord {
        src: me,
        until: me,
        scope: me,
        routine,
        part: 0,
        layer,
        dur_kind: dur::WHILE_ON_BATTLEFIELD,
        regs,
        ..CeRecord::ZERO
    };
    rec.set_controller(ctl);
    rec.set_flags(ce_flag::LOCKED);
    rec
}

/// Wrong engines `entry-copy-after-the-triggers` and `entry-copy-takes-the-pump` (debug builds
/// only): the copy's record is written by a batch of its own after the entering batch, so what
/// watched the entry saw the printed card (CR 603.6a); or the copy also takes the size the copied
/// permanent has now above its printed one (CR 707.2).
#[cold]
#[inline(never)]
pub(crate) fn wrong_records<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &Rows<'_>,
) -> Result<(), crate::act::ActError>
where
    G::Derived: Buffer,
{
    let (late, pump) = (late_record(), pumped());
    if !late && !pump {
        return Ok(());
    }
    for (i, mark) in rows.rows().iter().enumerate() {
        if chosen::link_of(mark) != Some(ENTRY_COPY_LINK) {
            continue;
        }
        let value = (mark.b >> 16) as u16 & !STAGED;
        let Some(h) = chosen_slot(g, value) else {
            continue;
        };
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        let v = d.view();
        let Some(c) = chars::get(&v, h) else {
            continue;
        };
        let (power, copy) = (chars::power(&v, h).unwrap_or(0), c.copy);
        let printed = chars::face_of(pcx.prog, copy).power;
        let Some(ctl) = chosen::chooser_in(g, rows.rows(), i, mark.a) else {
            continue;
        };
        let mut recs = [None, None];
        if late {
            recs[0] = Some(record(
                mark.a,
                ctl,
                copy_val::to_regs(copy),
                (BUILTIN_ENTRY_COPY_ROUTINE, layer::L1A),
            ));
        }
        if pump {
            let delta = power - printed;
            recs[1] = Some(record(
                mark.a,
                ctl,
                [delta, delta, 0],
                (gx_view::ce::BUILTIN_MOD_PT_ROUTINE, layer::L7C),
            ));
        }
        for rec in recs.into_iter().flatten() {
            let Some(k) = free_record(g, &[]) else {
                continue;
            };
            let mut words = [0u16; RECORD_WORDS];
            record_to_words(&rec, &mut words);
            let ev = Event::new(K::CeAdd, 0).with_c(k as u32);
            crate::act::act::<J, L, G>(g, d, log, pcx, &[ev], &[], &words)?;
        }
    }
    Ok(())
}

/// Stages move `mi`'s entry for the answer `value`; returns the payload words in use after it.
#[inline(never)]
fn one<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    mi: usize,
    (value, held, staging, mut used): (u16, u32, &mut [u16], usize),
) -> Result<usize, ReplError>
where
    G::Derived: Buffer,
{
    let mv = *rows.ev.get(mi).ok_or(ReplError::Staging)?;
    let Some((si, Some(printed))) = own::entering_move(g, pcx.prog, rows.rows(), &mv, true, false)
    else {
        return Ok(used);
    };
    let (mut e, tapped) = base_entry(pcx.prog, printed, held);
    let me = super::made_ref_of(g, &mv, si);
    let mut at = mi + 1;
    while rows
        .ev
        .get(at)
        .is_some_and(|r| at < rows.n && super::meld::is_child_after_move(r) && r.a == me)
    {
        at += 1;
    }
    let mut value_copied = None;
    if let Some(h) = chosen_slot(g, value) {
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        value_copied = chars::get(&d.view(), h).map(|c| c.copy);
    }
    if let Some(v) = value_copied {
        if !gx_state::mutant::on("entry-copy-keeps-printed-entry") {
            e = copied_entry(pcx.prog, v);
        }
        e.flags |= u8::from(tapped) * flags::TAPPED;
        if !late_record()
            && let Some(k) = free_record(g, rows.rows())
            && let Some(ctl) = chosen::chooser_in(g, rows.rows(), at, me)
        {
            let rec = record(
                me,
                ctl,
                copy_val::to_regs(v),
                (BUILTIN_ENTRY_COPY_ROUTINE, layer::L1A),
            );
            let words = staging
                .get_mut(used..used + RECORD_WORDS)
                .ok_or(ReplError::Staging)?;
            record_to_words(&rec, words);
            let ev = Event::new(K::CeAdd, mv.batch)
                .with_a(used as u32)
                .with_c(k as u32);
            used += RECORD_WORDS;
            insert(rows, at, ev)?;
            at += 1;
        }
        // The copied card may itself enter as a copy: ask again, the mark holding what the entry
        // is now. Each ask stages one more record, so the staging words bound a bot that always
        // picks the same permanent: a counted capacity stall (`ReplError::Staging`), not a loop.
        if e.copies().is_some() {
            insert(rows, at, again_row(mv.batch, me, v))?;
            return Ok(used);
        }
    }
    if super::remove_all::check(g, d, pcx, (si, super::meld::face(rows.rows(), &mv)), &mv)? {
        return Ok(used);
    }
    let seat = super::entry_seat(g, pcx.prog, si, &mv);
    let mut acc: grant::Counters = [(0, 0); grant::KINDS];
    (at, _) = own::apply_own(g, d, pcx, rows, &mut acc, (mi, at, si, me, &mv, &e))?;
    if let Some(c) = e.counted() {
        let n = super::counted_amount(g, d, pcx, c, (si, &mv))?;
        grant::add_counter(&mut acc, e.counters[0].0, n)?;
    }
    for (id, n) in acc {
        if n == 0 {
            break;
        }
        super::insert_counter(rows, at, mv.batch, me, seat, (id, n))?;
        at += 1;
    }
    if e.flags & flags::ECHO != 0
        && let Some(seat) = chosen::chooser_in(g, rows.rows(), at, me)
    {
        insert(rows, at, super::echo::seat_row(me, seat, mv.batch))?;
        at += 1;
    }
    if e.prepared {
        super::prepared::rows(g, pcx.prog, rows, (at, si, me, &mv))?;
    }
    Ok(used)
}
