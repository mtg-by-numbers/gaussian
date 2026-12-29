//! `gx-core::act::entering::prepared`: a permanent that enters prepared
//! (CR 723.3a, 614.1c, 614.12, 723.3c).
//!
//! The entry flag `gx_prog::enter::Entry::prepared` adds, after the move that
//! makes the permanent, the `Designate` of its prepared bit and the two rows
//! of the copy of its prepare spell in exile (`exec::prepare`): one batch, so
//! there is no moment in which it is on the battlefield and not prepared. Only
//! a card whose layout is the prepare layout gains it (723.3a), the same test
//! the `PREPARE` op makes.
//!
//! Cost: nothing for a face without the flag; else the row scan of one
//! free-slot pick.

use gx_state::event::{EmitStore, Event, EventKind as K, designation};
use gx_state::free_scan;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause};
use gx_view::ce::part::layout;
use gx_view::derive::Program;

use super::{create_owner, insert};
use crate::replace::{ReplError, Rows};

/// [`rows_as`] for an object that enters as its own card.
pub(super) fn rows<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    rows: &mut Rows<'_>,
    place: (usize, usize, u32, &Event),
) -> Result<usize, ReplError> {
    rows_as(g, prog, rows, place, None)
}

/// Inserts the prepared rows at `at` after the move of the object `me` (slot
/// `si`, staged as `ev`) and returns the index after them. `copied` is the card
/// it enters as a copy of: the prepare spell is part of what is copied (CR 723.2b, 614.12).
#[cold]
#[inline(never)]
pub(super) fn rows_as<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    rows: &mut Rows<'_>,
    (mut at, si, me, ev): (usize, usize, u32, &Event),
    copied: Option<u16>,
) -> Result<usize, ReplError> {
    let create = ev.cause == Cause::Create as u8;
    let (card, owner) = if create {
        (ev.b as u16, create_owner(ev))
    } else {
        let s = g.regions().slots.get(si).ok_or(ReplError::Staging)?;
        (s.card, s.owner())
    };
    // The wrong engine reads the printed card of a permanent that enters as a copy.
    let copied = copied.filter(|_| !gx_state::mutant::on("entry-copy-prepares-its-own-card"));
    let card = copied.unwrap_or(card);
    if prog.layout(card) != layout::PREPARE {
        return Ok(at);
    }
    // Staged creations carry a pre-picked free slot: start past every one a
    // row of this batch already holds (CR 111.1).
    let floor = rows
        .rows()
        .iter()
        .filter(|r| r.event_kind() == Some(K::ZoneMove) && r.cause == Cause::Create as u8)
        .map(|r| (r.a & 0xFFFF) as usize + 1)
        .max()
        .unwrap_or(0);
    let r = g.regions();
    let slot = free_scan::first_set_from(r.free, floor, r.slots.len()).ok_or(ReplError::Staging)?;
    let inc = r.slots.get(slot).map_or(0, |s| s.incarnation);
    let exile = zone::exile(r.n);
    // The wrong engine (scoped point `EntersPreparedLate`) leaves it unprepared.
    if gx_state::mutant::on("enters-prepared-late") {
        return Ok(at);
    }
    let des = Event::new(K::Designate, ev.batch)
        .with_a(me)
        .with_c(u32::from(designation::PREPARED));
    insert(rows, at, des)?;
    at += 1;
    for e in crate::exec::prepared_copy_rows(card, owner, ObjRef::from_u32(me), (slot, inc), exile)
    {
        let mut e = e;
        e.batch = ev.batch;
        insert(rows, at, e)?;
        at += 1;
    }
    Ok(at)
}
