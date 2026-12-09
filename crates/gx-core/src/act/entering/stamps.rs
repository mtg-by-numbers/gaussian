//! `gx-core::act::entering::stamps`: objects entering the battlefield in one
//! batch are stamped in APNAP order of the controllers they enter under
//! (CR 613.7m, 101.4; D15; 06 "Timestamps").
//!
//! `emit` hands out a stamp per `ZoneMove` row, in row order, so the order of
//! the rows is the order of the stamps. [`Seen`] reads the batch's moves onto
//! the battlefield in one pass and says whether their controllers are out of
//! APNAP order; only then does phase 1 sort the batch
//! (`replace::apnap_order`, a stable sort: one player's objects keep slot
//! order; the player's own choice of order is left, see 613.7m's row).
//!
//! Cost: a batch with fewer than two moves onto the battlefield, or whose
//! controllers are already in order, pays one seat compare per such move.

use gx_state::event::{EmitStore, Event, EventKind as K, SEAT_NONE};
use gx_state::zone::{self, Cause};
use gx_view::ce::stamp::apnap_rank;

/// The creator seat of a `Cause::Create` `ZoneMove`: `ev.seat()` when
/// `CREATE_PATCH` moves the patch id into `ev.b`'s top byte, else `(ev.b >> 24)`.
#[inline]
pub(crate) fn create_seat(ev: &Event) -> u8 {
    if ev.flags() & gx_state::event::emit::CREATE_PATCH != 0 {
        ev.seat()
    } else {
        (ev.b >> 24) as u8
    }
}

/// The seat the `ZoneMove` `ev` onto the battlefield enters under, `None` for
/// any other row (CR 110.2a, 707.2).
pub(crate) fn enters_seat<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> Option<u8> {
    if ev.event_kind() != Some(K::ZoneMove)
        || ev.cause == Cause::Cease as u8
        || gx_state::mutant::on("stamps-in-slot-order")
    {
        return None;
    }
    let n = g.regions().n;
    if zone::unpack_dest(ev.c()).0 != zone::battlefield(n) {
        return None;
    }
    if ev.cause == Cause::Create as u8 {
        return Some(create_seat(ev));
    }
    if ev.seat() != SEAT_NONE && usize::from(ev.seat()) < n {
        return Some(ev.seat());
    }
    let si = usize::from(gx_state::store::ObjRef::from_u32(ev.a).slot);
    let s = g.regions().slots.get(si)?;
    Some(if s.zone == zone::stack(n) {
        s.controller()
    } else {
        s.owner()
    })
}

/// The APNAP rank of `seat` now (0 for the active player).
pub(crate) fn rank_of<G: EmitStore + ?Sized>(g: &mut G, seat: u8) -> usize {
    let r = g.regions();
    apnap_rank(usize::from(r.turn_plan.active), r.n, usize::from(seat))
}

/// A pass over a batch's moves onto the battlefield.
#[derive(Default)]
pub(crate) struct Seen {
    last: Option<u8>,
    /// Two moves onto the battlefield are out of APNAP order.
    pub(crate) out: bool,
}

impl Seen {
    /// Reads `ev`, a row of the batch in order.
    #[inline]
    pub(crate) fn see<G: EmitStore + ?Sized>(&mut self, g: &mut G, ev: &Event) {
        let Some(seat) = enters_seat(g, ev) else {
            return;
        };
        if let Some(prev) = self.last
            && prev != seat
            && rank_of(g, prev) > rank_of(g, seat)
        {
            self.out = true;
        }
        self.last = Some(seat);
    }
}
