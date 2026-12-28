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
    if let Some(v) = super::copying::staged_copy(rows, ev) {
        let face = copy_val::face(v);
        return (face & copy_val::PROFILE == 0).then_some((copy_val::card(v), face));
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
    si: usize,
    at: (&Event, &[Event]),
) -> Result<(), ReplError>
where
    G::Derived: Buffer,
{
    if !ent.bare()
        && !gx_state::mutant::on("entry-grant-reads-printed-only")
        && let Some((p, _)) = remove_all::project(g, d, pcx, ent.target(si), at)?
    {
        ent.project(p);
    }
    Ok(())
}

/// Adds `n` counters of kind `id`, put by `seat`, to the object `me` that the move of row `i` makes. Phase 1
/// has settled the rows before `place`. Counters of one kind are one event (CR 122.6): they join the row that
/// phase 1 has settled or one it still comes to; with neither they are a row that it still comes to.
fn add<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    (i, place): (usize, usize),
    (me, seat, batch): (u32, u8, u16),
    (id, n): (u8, u16),
) -> Result<Retyped, ReplError>
where
    G::Derived: Buffer,
{
    let own = (rows.rows().iter()).position(|r| {
        r.event_kind() == Some(K::AddCounters) && r.a == me && (r.c() & 0xff) as u8 == id
    });
    let n = match own {
        Some(r) if r < place => crate::replace::later_counters(g, d, pcx, rows, (me, seat, id, n))?,
        None if i < place => {
            insert_counter(rows, place, batch, me, seat, (id, n))?;
            return Ok(Retyped::Waits);
        }
        _ => n,
    };
    put(rows, (i + 1, batch, me, seat), (id, n))?;
    Ok(Retyped::Done)
}

/// What [`after_type`] did to the batch.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Retyped {
    /// Nothing.
    Same,
    /// Counters were added: to a row that is settled, or to those phase 1 comes to in any case.
    Done,
    /// A row of counters stands at the place phase 1 goes on from: other effects may change it (CR
    /// 616.1f), in the order its player chooses (616.1).
    Waits,
}

/// Gathers the entry grants again for the object whose type mark is row
/// `mark` of `rows`, answered with creature type `ty`, and adds the counters
/// the type switches on. Phase 1 has settled the rows before row `place`. A
/// face-down object has no abilities and keeps what it had.
pub(crate) fn after_type<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    (mark, ty, place): (usize, u16, usize),
) -> Result<Retyped, ReplError>
where
    G::Derived: Buffer,
{
    let prog = pcx.prog;
    if ty == 0 || !prog.has_entry_grants() || gx_state::mutant::on("entry-type-choice-gathers-once")
    {
        return Ok(Retyped::Same);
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
        return Ok(Retyped::Same);
    };
    let ev = *rows.ev.get(i).ok_or(ReplError::Staging)?;
    let Some((si, _)) = own::entering_move(g, prog, rows.rows(), &ev, prog.has_entries(), true)
    else {
        return Ok(Retyped::Same);
    };
    if super::face_down_profile(rows.rows(), &ev).is_some() {
        return Ok(Retyped::Same);
    }
    if face_of(g, rows.rows(), si, &ev).is_none_or(|f| !adds_chosen(prog, f)) {
        return Ok(Retyped::Same);
    }
    let Some(mut ent) = grant::entering_info(g, prog, rows.rows(), si, &ev, None) else {
        return Ok(Retyped::Same);
    };
    project(g, d, pcx, &mut ent, si, (&ev, rows.rows()))?;
    let mut granters = Granters::read(g, d, pcx)?;
    let none: Counters = [(0, 0); grant::KINDS];
    // A choice a grant poses is asked when the object enters, never here.
    let had = true;
    let (before, _) = grant::counters(&mut *g, &*d, &mut granters, prog, (&ent, ev.a, had), none)?;
    ent.with_subtype(ty);
    let (after, _) = grant::counters(&mut *g, &*d, &mut granters, prog, (&ent, ev.a, had), none)?;
    let seat = super::entry_seat(g, prog, si, &ev);
    let mut out = Retyped::Same;
    for (id, n) in after {
        if n == 0 {
            break;
        }
        let was = before
            .iter()
            .find(|p| p.1 != 0 && p.0 == id)
            .map_or(0, |p| p.1);
        if n > was {
            match add(
                g,
                d,
                pcx,
                rows,
                (i, place),
                (me, seat, ev.batch),
                (id, n - was),
            )? {
                Retyped::Waits => out = Retyped::Waits,
                done if out == Retyped::Same => out = done,
                _ => {}
            }
        }
    }
    Ok(out)
}
