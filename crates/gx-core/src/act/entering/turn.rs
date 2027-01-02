//! "As this transforms" modifiers on `SetFace` (CR 701.27i, 701.28a, 614.12), and "as this is turned face
//! up" ones on `TurnFaceUp` (CR 708.11).

use super::exceptions::Exceptions;
use gx_prog::enter::Entry;
use gx_prog::filter::FilterCx;
use gx_state::event::emit::face_change;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, status};
use gx_view::ce::part::copy_val;
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, Program, PullCx, Source, ViewId};

use super::{chosen, counted_over, insert, insert_counter, remove_all};
use crate::act::ActError;
use crate::replace::{ReplError, Rows};

/// Whether `ev` is a transform or convert `SetFace` row (CR 701.27i, 701.28a), or turns a permanent face up
/// (CR 708.11).
#[inline]
pub(crate) fn is_turn(ev: &Event) -> bool {
    is_flip(ev) || ev.kind == K::TurnFaceUp as u8
}

fn is_flip(ev: &Event) -> bool {
    ev.kind == K::SetFace as u8
        && (ev.cause == face_change::TRANSFORM
            || (ev.cause == face_change::CONVERT
                && !gx_state::mutant::on("turn-entry-transform-only")))
}

/// The face read for `SetFace` `ev`: the face turned to (`ev.c()`, CR 701.27i), or `s.face` for a
/// same-faces double-faced token whose `slot.face` does not change (CR 707.8a).
#[inline]
pub(crate) fn target_face(ev: &Event, s: &Slot) -> u8 {
    if gx_state::mutant::on("turn-entry-reads-old-face")
        || ev.flags() & face_change::SAME_FACE_FLAG != 0
    {
        s.face
    } else {
        ev.c() as u8
    }
}

/// Engine point (CR 701.27i): emit turn-entry counters in a later batch.
#[cold]
pub(crate) fn after_flip() -> bool {
    gx_state::mutant::on("turn-entry-after-flip")
}

/// Whether `ev` is a transform/convert with a non-empty turn entry, or turns a permanent face up: what that
/// one says as it is turned is known only once its characteristics are (CR 708.10).
pub(super) fn has_entry<G: EmitStore + ?Sized>(g: &mut G, prog: &dyn Program, ev: &Event) -> bool {
    ev.kind == K::TurnFaceUp as u8 || is_flip(ev) && entry_for(g, prog, ev).is_some()
}

fn entry_for<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ev: &Event,
) -> Option<(usize, u16, u8, Entry)> {
    let r = g.regions();
    let si = store::resolve(r.slots, ObjRef::from_u32(ev.a))? as usize;
    let s = r
        .slots
        .get(si)
        .filter(|s| s.zone == zone::battlefield(r.n))?;
    let face = target_face(ev, s);
    let e = prog.turn_entry(s.card, face);
    (e.any() && !e.up).then_some((si, s.card, face, e))
}

/// What is modified as the face-down permanent `ev` turns up is turned: read from what it is face up, after the
/// effects that change its copiable values or take its abilities (CR 708.10, 708.11, 613.1).
fn up_entry<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    ev: &Event,
) -> Result<Option<(usize, Entry)>, ReplError>
where
    G::Derived: Buffer,
{
    // Engine point (CR 708.11; wrong): what is to happen as it is turned face up does not.
    if gx_state::mutant::on("turned-up-says-nothing") {
        return Ok(None);
    }
    let r = g.regions();
    let Some(si) = store::resolve(r.slots, ObjRef::from_u32(ev.a)).map(usize::from) else {
        return Ok(None);
    };
    let down = |s: &Slot| s.zone == zone::battlefield(r.n) && s.status & status::FACE_DOWN != 0;
    if !r.slots.get(si).is_some_and(down) {
        return Ok(None);
    }
    let up = chars::face_up(&*g, d, &pcx.prog, &mut pcx.work, si).map_err(ReplError::Derive)?;
    // Engine point (CR 708.11, 613.1f; wrong): it does so even if an effect takes its abilities.
    let kept = gx_state::mutant::on("turned-up-keeps-lost-abilities");
    let Some(up) = up.filter(|c| kept || c.flags & ch_flag::LOST_ALL == 0) else {
        return Ok(None);
    };
    let face = copy_val::face(up.copy);
    if face & copy_val::PROFILE != 0 {
        return Ok(None);
    }
    // Engine point (CR 708.10; wrong): a copy does what its own card says.
    let card = if gx_state::mutant::on("turned-up-copy-reads-its-card") {
        g.regions().slots.get(si).map_or(0, |s| s.card)
    } else {
        copy_val::card(up.copy)
    };
    let e = pcx.prog.turn_entry(card, face);
    Ok((e.any() && e.up).then_some((si, e)))
}

/// The counters staged at `at` as the permanent in slot `si` is turned by `ev`; the row after them.
fn put<G: EmitStore + Source>(
    (g, d, pcx): (&mut G, &mut G::Derived, &mut PullCx<'_>),
    rows: &mut Rows<'_>,
    (mut at, si, ev, e): (usize, usize, &Event, &Entry),
) -> Result<usize, ReplError>
where
    G::Derived: Buffer,
{
    let seat = counter_seat(g, &d.view(), pcx.prog, si);
    let fixed = e.counters.into_iter().map(|(id, n)| (id, u16::from(n)));
    let mut all: [(u8, u16); 2] = [(0, 0); 2];
    all.iter_mut().zip(fixed).for_each(|(to, c)| *to = c);
    if let Some(c) = e.counted() {
        let you = chars::controller_at(&d.view(), si).unwrap_or(seat);
        let cx = FilterCx {
            controller: you,
            source: ev.a,
            ..FilterCx::EMPTY
        };
        all[0].1 = counted_over(g, d, pcx, c, (&cx, Some(si)))?;
    }
    for (id, n) in all.into_iter().filter(|&(_, n)| n != 0) {
        insert_counter(rows, at, ev.batch, ev.a, seat, (id, n))?;
        at += 1;
    }
    Ok(at)
}

fn counter_seat<G: EmitStore + ?Sized>(
    g: &mut G,
    d: &gx_view::derive::View<'_>,
    prog: &dyn Program,
    si: usize,
) -> u8 {
    let s = g.regions().slots.get(si);
    let ctl = chars::controller_at(d, si).unwrap_or_else(|| s.map_or(0, |s| s.controller()));
    prog.entry_counter_seat(ctl, s.map_or(0, |s| s.owner()))
}

/// Stages "as this transforms" marks and counters after each `SetFace` in `rows`.
#[cold]
#[inline(never)]
pub(super) fn apply<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    let (mut choosing, mut i) = (false, 0);
    while i < rows.n {
        let ev = *rows.ev.get(i).ok_or(ReplError::Staging)?;
        if ev.kind == K::TurnFaceUp as u8 {
            if let Some((si, e)) = up_entry(g, d, pcx, &ev)? {
                let mut at = i + 1;
                for link in chosen::links(&e) {
                    insert(rows, at, chosen::mark_row(ev.batch, ev.a, link))?;
                    at += 1;
                    choosing = true;
                }
                i = put((g, d, pcx), rows, (at, si, &ev, &e))?;
            } else {
                i += 1;
            }
            continue;
        }
        let Some((si, card, face, e)) = is_flip(&ev).then(|| entry_for(g, pcx.prog, &ev)).flatten()
        else {
            i += 1;
            continue;
        };
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        if chars::get(&d.view(), si).is_some_and(|c| c.flags & ch_flag::LOST_ALL != 0)
            || remove_all::check(
                g,
                d,
                pcx,
                (si, Some((card, face)), Exceptions::NONE),
                (&ev, &[]),
            )?
        {
            i += 1;
            continue;
        }
        let mut at = i + 1;
        for link in chosen::links(&e) {
            insert(rows, at, chosen::mark_row(ev.batch, ev.a, link))?;
            at += 1;
            choosing = true;
        }
        if !after_flip() {
            at = put((g, d, pcx), rows, (at, si, &ev, &e))?;
        }
        i = at;
    }
    Ok(choosing)
}

/// Drops turn-entry mark and counter rows after a phase-1-dropped `SetFace`.
#[cold]
#[inline(never)]
pub(crate) fn drop_staged(rows: &mut Rows<'_>, at: usize, me: u32) {
    while let Some(&r) = rows.ev.get(at) {
        let keep = at < rows.n
            && r.a == me
            && (r.kind == K::AddCounters as u8
                || (r.kind == K::LinkSet as u8 && chosen::is_mark(&r)));
        if !keep {
            break;
        }
        rows.remove(at);
    }
}

/// Wrong engine (`after_flip`): emits turn-entry counters in a follow-up batch.
#[cold]
#[inline(never)]
pub(crate) fn emit_after<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    committed: &[Event],
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    let (mut out, mut n) = ([Event::ZERO; 16], 0usize);
    for ev in committed {
        let Some((si, _, _, e)) = is_flip(ev).then(|| entry_for(g, pcx.prog, ev)).flatten() else {
            continue;
        };
        pcx.pull(&*g, d, ViewId::Chars)
            .map_err(|err| ActError::Replace(ReplError::Derive(err)))?;
        let seat = counter_seat(g, &d.view(), pcx.prog, si);
        for (id, cnt) in e.counters.into_iter().filter(|&(_, c)| c != 0) {
            if let Some(dst) = out.get_mut(n) {
                *dst = Event::new(K::AddCounters, 0)
                    .with_a(ev.a)
                    .with_c(u32::from(id) | u32::from(cnt) << 8)
                    .with_seat(seat);
                n += 1;
            }
        }
    }
    if let Some(slice) = out.get(..n).filter(|s| !s.is_empty()) {
        crate::act::act::<J, L, G>(g, d, log, pcx, slice, &[], &[])?;
    }
    Ok(())
}
