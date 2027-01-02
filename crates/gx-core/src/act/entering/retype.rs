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
use crate::chosen::CHOSEN_TYPE_LINK;
use crate::replace::{ReplError, Rows};
use gx_prog::chosen::{Marks, kind};
use gx_prog::enter::Entry;
use gx_prog::filter::FilterCx;
use gx_prog::spell::Cond;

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

/// The count of the counters of entry `e` when it reads the type or the player chosen as it enters (CR 607.2d,
/// 614.12a).
pub(super) fn counts_chosen(e: &Entry) -> Option<&Cond> {
    e.counted().filter(|c| c.filter.reads_chosen())
}

/// Whether the type that the object of the move `ev` (slot `si`) chooses as it enters is asked before phase 1
/// looks at its counters: the object is that type itself, or its counters are counted by the choice. The choice changes how it enters, and the counters
/// it gets are an event inside its entering, so what applies to them comes after it (CR 616.1g, 614.12). So is the
/// loss of the life paid for it (CR 119.4).
pub(super) fn asked_early<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    rows: &[Event],
    (si, ev, e): (usize, &Event, &Entry),
) -> bool {
    if counts_chosen(e).is_some() {
        // Engine point (CR 616.1g, wrong): no effect is applied to the counters the choice brings.
        return !gx_state::mutant::on("chosen-count-meets-nothing");
    }
    // Engine point (CR 616.1g, wrong): no effect is applied to the loss of the life paid.
    if e.any_life() && !gx_state::mutant::on("enter-life-meets-nothing") {
        return true;
    }
    e.choose.contains(&kind::TYPE)
        // Engine point (CR 616.1g, wrong): no effect is applied to the counters the type brings.
        && !gx_state::mutant::on("type-counters-meet-nothing")
        && face_of(g, rows, si, ev).is_some_and(|f| adds_chosen(prog, f))
}

/// The creature type the object of the move `ev` (slot `si`) in `rows` has named for itself as it enters; `None`
/// before the answer, and for an object that is not that type (CR 614.12, 616.1f).
#[cold]
#[inline(never)]
pub(super) fn named<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    rows: &[Event],
    (si, ev): (usize, &Event),
) -> Option<u16> {
    let mark = rows.iter().find(|r| {
        r.a as u16 == ev.a as u16
            && chosen::link_of(r) == Some(CHOSEN_TYPE_LINK)
            && !chosen::pending(r)
    })?;
    // Engine point (CR 614.12, wrong): the effects on its counters read it without the type.
    if gx_state::mutant::on("named-type-unread") {
        return None;
    }
    let ty = (mark.b >> 16) as u16;
    (ty != 0 && face_of(g, rows, si, ev).is_some_and(|f| adds_chosen(prog, f))).then_some(ty)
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
    if !ent.bare() && !gx_state::mutant::on("entry-grant-reads-printed-only") {
        ent.read(si, |target| {
            Ok(remove_all::project(g, d, pcx, target, at)?.map(|(p, _)| p))
        })?;
    }
    Ok(())
}

/// What the answer `value` to the type or player mark at row `mark` of `rows` brings: the counters counted by the
/// choice (CR 607.2d, 614.12a, 122.6) and those of the grants that a type switches on ([`after_type`]). Whether it
/// added any.
pub(crate) fn after_choice<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    (mark, value): (usize, u16),
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    let counted = count_chosen(g, d, pcx, rows, (mark, value))?;
    let link = rows.ev.get(mark).and_then(chosen::link_of);
    let typed = link == Some(CHOSEN_TYPE_LINK) && after_type(g, d, pcx, rows, (mark, value))?;
    Ok(counted || typed)
}

/// Adds the counters of the object of row `mark` that are counted by its choice `value`; whether there are any.
fn count_chosen<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    (mark, value): (usize, u16),
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    let row = *rows.ev.get(mark).ok_or(ReplError::Staging)?;
    let kind = chosen::link_of(&row).and_then(gx_prog::chosen::of_link);
    let (Some(kind), Some(i)) = (kind, move_of(rows, mark)) else {
        return Ok(false);
    };
    let ev = *rows.ev.get(i).ok_or(ReplError::Staging)?;
    let said = own::entering_move(g, pcx.prog, rows.rows(), &ev, true, false);
    // CR 616.1c, 707.5: what enters as a copy counts as the copied card says, whether that waited or not.
    let copied = super::copying::copied((pcx.prog, g.regions().patches), rows.rows(), &ev);
    let said = said.and_then(|(si, e)| Some((si, copied.or(e)?)));
    let Some((si, e)) = said.filter(|(_, e)| counts_chosen(e).is_some()) else {
        return Ok(false);
    };
    let Some(c) = counts_chosen(&e) else {
        return Ok(false);
    };
    let mut cx = FilterCx {
        controller: own::counted_ctl(g, si, &ev),
        ..FilterCx::EMPTY
    };
    // Engine point (CR 607.2d, wrong): the count does not know what was chosen.
    if !gx_state::mutant::on("enter-count-choice-unread") {
        gx_view::chars::chosen::set_cx(&mut cx, Marks::EMPTY.with(kind, value));
    }
    let n = super::counted_over(g, d, pcx, c, (&cx, None))?;
    if n == 0 {
        return Ok(false);
    }
    let seat = super::entry_seat(g, pcx.prog, si, &ev);
    let id = e.counters[0].0;
    put(rows, (i + 1, ev.batch, row.a, seat), (id, n)).map(|()| true)
}

/// The row of the move that puts the object of row `mark` onto the battlefield.
fn move_of(rows: &Rows<'_>, mark: usize) -> Option<usize> {
    let slot = gx_state::store::ObjRef::from_u32(rows.ev.get(mark)?.a).slot;
    (0..mark).rev().find(|&i| {
        rows.ev.get(i).is_some_and(|m| {
            m.event_kind() == Some(K::ZoneMove)
                && m.cause != Cause::Cease as u8
                && gx_state::store::ObjRef::from_u32(m.a).slot == slot
        })
    })
}

/// Gathers the entry grants again for the object whose type mark is row
/// `mark` of `rows`, answered with creature type `ty`, and adds the counters
/// the type switches on: whether it added any. Phase 1 has not settled the counters of
/// the object, as the type is asked before them ([`asked_early`]). A
/// face-down object has no abilities and keeps what it had.
fn after_type<G: EmitStore + Source>(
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
    let Some(i) = move_of(rows, mark) else {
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
    project(g, d, pcx, &mut ent, si, (&ev, rows.rows()))?;
    let mut granters = Granters::read(g, d, pcx)?;
    let none: Counters = [(0, 0); grant::KINDS];
    // A choice a grant poses is asked when the object enters, never here.
    let had = true;
    let (before, _) = grant::counters(&mut *g, &*d, &mut granters, prog, (&ent, ev.a, had), none)?;
    ent.with_subtype(ty);
    let (after, _) = grant::counters(&mut *g, &*d, &mut granters, prog, (&ent, ev.a, had), none)?;
    let seat = super::entry_seat(g, prog, si, &ev);
    let mut out = false;
    for (id, n) in after {
        if n == 0 {
            break;
        }
        let was = before
            .iter()
            .find(|p| p.1 != 0 && p.0 == id)
            .map_or(0, |p| p.1);
        if n > was {
            put(rows, (i + 1, ev.batch, me, seat), (id, n - was))?;
            out = true;
        }
    }
    Ok(out)
}
