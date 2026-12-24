//! `gx-core::act::entering::chapter`: read ahead (CR 702.155a-b, 715.3b).
//!
//! "As this Saga enters, its controller chooses a number from 1 to its final
//! chapter number. It enters with that many lore counters" is a choice made
//! as the permanent enters (CR 614.1c, 614.12), staged like the size choice
//! of [`super::chosen`]: one [`READ_AHEAD_LINK`] mark row, holding
//! `MARK_PENDING` until the controller answers, then one lore `AddCounters`
//! row of amount 1 (merged with any counters the entry grants) that the
//! answer raises to the chosen number (`control::replace`'s entry stage). The
//! face carries no intrinsic lore counter of its own (CR 715.3a does not apply
//! to a Saga with read ahead). The mark is per-turn, so it exists exactly the
//! turn the Saga entered (CR 702.155a; `trigger::program::chapter`).
//!
//! Cost: runs only for a program that serves Sagas, once per move onto the
//! battlefield of a batch that staged an entry.

use gx_state::event::{EmitStore, Event};
use gx_state::store::{self, ObjRef};
use gx_state::zone::Cause;
use gx_view::ce::part::copy_val;
use gx_view::chars;
use gx_view::derive::Program;

pub(crate) use crate::marks::link::READ_AHEAD as READ_AHEAD_LINK;

/// Whether `(card, face)` makes its Saga choose a chapter as it enters
/// (CR 702.155b): it has read ahead and at least one chapter ability.
#[inline]
pub(super) fn face_ahead(prog: &dyn Program, card: u16, face: u8) -> bool {
    prog.has_sagas() && prog.read_ahead(card, face) && prog.final_chapter(card, face) > 0
}

/// The printed `(card, face)` the move `ev` onto the battlefield makes (the
/// move's own face, else its slot's; a `Cause::Create` copy's copied face), or
/// `None` for a face-down profile or an object that is gone.
pub(crate) fn move_face<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ev: &Event,
) -> Option<(u16, u8)> {
    let (card, face) = if ev.cause == Cause::Create as u8 {
        (ev.b as u16, (ev.b >> 16) as u8)
    } else {
        let r = g.regions();
        let si = store::resolve(r.slots, ObjRef::from_u32(ev.a))?;
        let s = r.slots.get(usize::from(si))?;
        (s.card, super::enter_face_of(ev, s))
    };
    (face & copy_val::PROFILE == 0).then(|| (card, chars::printed_face(prog, card, face)))
}

/// Whether the move `ev` of `rows` makes a Saga with read ahead (CR 702.155b), by the face of what it
/// enters as a copy of when it does (CR 707.2, 614.12).
#[inline]
pub(super) fn ahead<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    rows: &[Event],
    ev: &Event,
) -> bool {
    if !prog.has_sagas() {
        return false;
    }
    let copied = super::copying::enters_as(super::copying::staged_copy(rows, ev));
    let made = match copied {
        Some(v) => {
            let (card, face) = (copy_val::card(v), copy_val::face(v));
            (face & copy_val::PROFILE == 0).then(|| (card, chars::printed_face(prog, card, face)))
        }
        None => move_face(g, prog, ev),
    };
    made.is_some_and(|(card, face)| face_ahead(prog, card, face))
}
