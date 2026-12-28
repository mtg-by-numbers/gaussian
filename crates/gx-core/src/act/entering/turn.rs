//! "As this transforms" modifiers on `SetFace` (CR 701.27i, 701.28a, 614.12).

use super::exceptions::Exceptions;
use gx_prog::enter::Entry;
use gx_state::event::emit::face_change;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::{self, ObjRef};
use gx_state::zone;
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, Program, PullCx, Source, ViewId};

use super::{chosen, insert, insert_counter, remove_all};
use crate::act::ActError;
use crate::replace::{ReplError, Rows};

/// Whether `ev` is a transform or convert `SetFace` row (CR 701.27i, 701.28a).
#[inline]
pub(crate) fn is_turn(ev: &Event) -> bool {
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

/// Whether `ev` is a transform/convert with a non-empty turn entry.
pub(super) fn has_entry<G: EmitStore + ?Sized>(g: &mut G, prog: &dyn Program, ev: &Event) -> bool {
    is_turn(ev) && entry_for(g, prog, ev).is_some()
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
    e.any().then_some((si, s.card, face, e))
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
        let Some((si, card, face, e)) = is_turn(&ev).then(|| entry_for(g, pcx.prog, &ev)).flatten()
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
        let (seat, mut at) = (counter_seat(g, &d.view(), pcx.prog, si), i + 1);
        for link in chosen::links(&e) {
            insert(rows, at, chosen::mark_row(ev.batch, ev.a, link))?;
            at += 1;
            choosing = true;
        }
        if !after_flip() {
            for (id, n) in e.counters.into_iter().filter(|&(_, n)| n != 0) {
                insert_counter(rows, at, ev.batch, ev.a, seat, (id, u16::from(n)))?;
                at += 1;
            }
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
        let Some((si, _, _, e)) = is_turn(ev).then(|| entry_for(g, pcx.prog, ev)).flatten() else {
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
