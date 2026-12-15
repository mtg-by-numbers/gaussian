//! `gx_core::act::entering::retype`: the entry grants a creature type chosen
//! as the permanent enters switches on (CR 614.12, 614.12a, 616.1f, 614.5).
//!
//! Staging gathers the grants of a batch before any "as this enters, choose"
//! question is asked, so the entering object is tested without the type it is
//! about to choose. A permanent whose own static makes it the chosen type in
//! addition to its others is that type from the moment it enters, and a
//! granter that names the same type then applies to it. After the type is
//! answered, [`after_type`] gathers the grants again for that object with the
//! type applied and adds only the counters the first gathering did not give
//! (614.5: nothing applies twice). No question is asked again.

use gx_state::event::emit::enter_face;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::zone::Cause;
use gx_view::ce::part::{Op, Program, copy_val, zone_bit};
use gx_view::derive::{Buffer, PullCx, Source};

use super::grant::{self, Counters, Entering, Granters};
use super::{chosen, insert_counter, meld, own, remove_all};
use crate::replace::{ReplError, Rows};

/// The `(card, face)` the move `ev` enters as, `None` for a face-down profile.
fn face_of<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &[Event],
    si: usize,
    ev: &Event,
) -> Option<(u16, u8)> {
    // CR 616.1c, 707.5: the copy chosen first is the card it enters as.
    if let Some(v) = super::copying::staged_copy(rows, ev)
        && copy_val::face(v) & copy_val::PROFILE == 0
    {
        return Some((copy_val::card(v), copy_val::face(v)));
    }
    if ev.cause == Cause::Create as u8 {
        let face = (ev.b >> 16) as u8;
        return (face & copy_val::PROFILE == 0).then_some((ev.b as u16, face));
    }
    if let Some(mf) = meld::face(rows, ev) {
        return Some(mf);
    }
    let s = *g.regions().slots.get(si)?;
    let face = if ev.b & !enter_face::TAPPED != 0 {
        (ev.b & enter_face::FACE) as u8
    } else {
        s.face
    };
    Some((s.card, face))
}

/// Whether face `(card, face)` has a static that makes the permanent itself
/// the creature type its controller chose (CR 205.3m, 613.1d, 614.12).
fn adds_chosen(prog: &dyn Program, (card, face): (u16, u8)) -> bool {
    prog.statics(card, face).iter().any(|st| {
        (st.zones == 0 || st.zones & zone_bit::BATTLEFIELD != 0)
            && (0..st.parts).any(|i| {
                gx_view::ce::part_of(prog, st.routine, i)
                    .is_some_and(|p| p.op == Op::AddChosenType && p.filter.self_only)
            })
    })
}

/// Raises the entering counters of object `me` in `rows`, which `from` is the
/// first row after its move, by `extra` (CR 122.6: one kind is one event):
/// the row of that kind when there is one, else a new row after the object's
/// own rows.
fn put(
    rows: &mut Rows<'_>,
    (from, batch, me, seat): (usize, u16, u32, u8),
    (id, n): (u8, u16),
) -> Result<(), ReplError> {
    let end = rows.n;
    if let Some(r) = rows.ev.get_mut(from..end).and_then(|t| {
        t.iter_mut()
            .find(|r| r.kind == K::AddCounters as u8 && r.a == me && (r.c() & 0xff) as u8 == id)
    }) {
        let amount = ((r.c() >> 8) + u32::from(n)).min(0xFF_FFFF);
        *r = r.with_c(u32::from(id) | amount << 8);
        return Ok(());
    }
    let mut at = from;
    while rows.ev.get(at).is_some_and(|r| {
        at < rows.n && r.a == me && (meld::is_child_after_move(r) || chosen::is_mark(r))
    }) {
        at += 1;
    }
    insert_counter(rows, at, batch, me, seat, (id, n))
}

/// Reads `ent` as it would exist on the battlefield, continuous effects
/// included (CR 614.12, 701.7b), as every grant test does.
pub(super) fn project<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    ent: &mut Entering,
    target: (usize, Option<(u16, u8)>),
    ev: &Event,
) -> Result<(), ReplError>
where
    G::Derived: Buffer,
{
    if ent.is_printed()
        && !gx_state::mutant::on("entry-grant-reads-printed-only")
        && let Some((p, _)) = remove_all::project(
            g,
            d,
            pcx,
            (target.0, ent.copied_face().or(target.1), ent.patch()),
            ev,
        )?
    {
        ent.project(p);
    }
    Ok(())
}

/// Gathers the entry grants again for the object whose type mark is row
/// `mark` of `rows`, answered with creature type `ty`, and adds the counters
/// the type switches on. Returns whether a row changed. A face-down object has
/// no abilities and keeps what it had.
pub(crate) fn after_type<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    (mark, ty): (usize, u16),
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    let prog = pcx.prog;
    if ty == 0 || !prog.has_entry_grants() || gx_state::mutant::on("entry-type-choice-gathers-once")
    {
        return Ok(false);
    }
    let me = rows.ev.get(mark).ok_or(ReplError::Staging)?.a;
    let slot = gx_state::store::ObjRef::from_u32(me).slot;
    let Some(i) = (0..mark).rev().find(|&i| {
        rows.ev.get(i).is_some_and(|m| {
            m.event_kind() == Some(K::ZoneMove)
                && m.cause != Cause::Cease as u8
                && gx_state::store::ObjRef::from_u32(m.a).slot == slot
        })
    }) else {
        return Ok(false);
    };
    let ev = *rows.ev.get(i).ok_or(ReplError::Staging)?;
    let Some((si, _)) = own::entering_move(g, prog, rows.rows(), &ev, prog.has_entries(), true)
    else {
        return Ok(false);
    };
    if super::face_down_profile(rows.rows(), &ev).is_some() {
        return Ok(false);
    }
    if face_of(g, rows.rows(), si, &ev).is_none_or(|f| !adds_chosen(prog, f)) {
        return Ok(false);
    }
    let Some(mut ent) = grant::entering_info(g, prog, rows.rows(), si, &ev, None) else {
        return Ok(false);
    };
    let mf = meld::face(rows.rows(), &ev);
    project(g, d, pcx, &mut ent, (si, mf), &ev)?;
    let mut granters = Granters::read(g, d, pcx)?;
    let none: Counters = [(0, 0); grant::KINDS];
    // A choice a grant poses is asked when the object enters, never here.
    let had = true;
    let (before, _) = grant::counters(&mut *g, &*d, &mut granters, prog, (&ent, had), none)?;
    ent.with_subtype(ty);
    let (after, _) = grant::counters(&mut *g, &*d, &mut granters, prog, (&ent, had), none)?;
    let seat = super::entry_seat(g, prog, si, &ev);
    let mut changed = false;
    for (id, n) in after {
        if n == 0 {
            break;
        }
        let was = before
            .iter()
            .find(|p| p.1 != 0 && p.0 == id)
            .map_or(0, |p| p.1);
        if n > was {
            // The counters are put in after phase 1 has run, so a replacement
            // of counters going on a permanent would not see them.
            refuse_when_counters_replaced(g, d, pcx)?;
            put(rows, (i + 1, ev.batch, me, seat), (id, n - was))?;
            changed = true;
        }
    }
    Ok(changed)
}

/// Refuses by name when any replacement of counters put on something is in
/// play (CR 614.12, 616.1f): [`after_type`] adds its counters after the stage
/// that applies such an effect, so it would leave them unmodified. Nothing
/// compiles to such an effect today; when one does, either the added row goes
/// through that stage or this refusal and the effect's lowering are lifted
/// together.
fn refuse_when_counters_replaced<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
) -> Result<(), ReplError>
where
    G::Derived: Buffer,
{
    gx_view::repl_index::refresh_only(g, d, &pcx.prog, &mut pcx.work)?;
    let idx = gx_view::repl_index::read(&*d)?;
    if idx.kinds() & K::AddCounters.mask() != 0 {
        return Err(ReplError::EntryCounterReplaced);
    }
    Ok(())
}
