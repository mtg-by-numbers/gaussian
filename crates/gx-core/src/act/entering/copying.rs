//! `gx-core::act::entering::copying`: "you may have it enter as a copy of a permanent on the
//! battlefield" (CR 614.1c, 614.12, 614.12a, 616.1c, 707.2, 707.5, 707.6).
//!
//! A face whose [`Entry::copies`](gx_prog::enter::Entry::copies) is set stages one
//! [`ENTRY_COPY_LINK`](crate::chosen::ENTRY_COPY_LINK) mark after its move and nothing else of its
//! own entry: the question comes first, in the read-ahead stage (CR 616.1c). The chosen permanent
//! is no target, and only one already on the battlefield passes.
//!
//! The answer is the permanent's slot plus 1, or 0 for none. [`restage`] then takes each mark out
//! and stages the entry of the card the chosen permanent's copiable values name (CR 614.12, 707.6),
//! or the printed one for none, and with a permanent chosen one layer-1a `CeAdd` of
//! [`BUILTIN_ENTRY_COPY_ROUTINE`] in the same batch, lasting while the object is on the
//! battlefield (CR 603.6a, 707.2): what `chars` holds as `copy`, with counters and size effects out.
//!
//! Cost: nothing unless the program has an entry that may copy and a move enters with it.

use gx_prog::enter::{Entry, flags};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{EmitStore, Event, EventKind as K};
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

/// Whether `ev` is a mark of this kind that its controller has answered.
fn answered(ev: &Event) -> bool {
    chosen::link_of(ev) == Some(ENTRY_COPY_LINK) && !chosen::pending(ev)
}

/// The entry of the card and face a copy value names; it never asks to copy again (CR 614.12).
fn copied_entry(prog: &dyn Program, v: u32) -> Entry {
    let face = copy_val::face(v);
    let mut e = own::active_entry(prog, copy_val::card(v), face).unwrap_or(Entry::NONE);
    e.copy = gx_prog::spell::Cond::NONE;
    e
}

/// Stages the entry and the copy record of every move whose copy mark is answered. `pay` is the
/// batch's payload staging and the words of it in use.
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
        rows.remove(i);
        let Some(mi) = (0..i).rev().find(|&j| {
            rows.ev.get(j).is_some_and(|m| {
                m.event_kind() == Some(K::ZoneMove) && super::made_ref(m) == mark.a
            })
        }) else {
            continue;
        };
        let value = (mark.b >> 16) as u16;
        used = one(g, d, pcx, rows, mi, (value, staging, used))?;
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

/// The slot an answer `value` names, if it is still a phased-in permanent on the battlefield.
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

/// Stages move `mi`'s entry for the answer `value`; returns the payload words in use after it.
#[inline(never)]
fn one<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    mi: usize,
    (value, staging, mut used): (u16, &mut [u16], usize),
) -> Result<usize, ReplError>
where
    G::Derived: Buffer,
{
    let mv = *rows.ev.get(mi).ok_or(ReplError::Staging)?;
    let Some((si, Some(printed))) = own::entering_move(g, pcx.prog, rows.rows(), &mv, true, false)
    else {
        return Ok(used);
    };
    let tapped = printed.copies().is_some_and(|(_, t)| t);
    let mut e = printed;
    e.copy = gx_prog::spell::Cond::NONE;
    let me = super::made_ref_of(g, &mv, si);
    let mut at = mi + 1;
    while rows
        .ev
        .get(at)
        .is_some_and(|r| at < rows.n && super::meld::is_child_after_move(r) && r.a == me)
    {
        at += 1;
    }
    let slot = chosen_slot(g, value);
    if slot.is_some() {
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
    }
    if let Some(v) = slot.and_then(|h| chars::get(&d.view(), h)).map(|c| c.copy) {
        e = copied_entry(pcx.prog, v);
        e.flags |= u8::from(tapped) * flags::TAPPED;
        if let Some(k) = free_record(g, rows.rows())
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
