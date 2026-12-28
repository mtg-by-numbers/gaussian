//! `gx-core::act::counters_put`: who put counters on an object this turn (CR 122.6): beside each
//! `AddCounters` row of an object the batch writes the object's `marks::link::COUNTERS_PUT` mark,
//! with the player who puts them added to it. The counters an object enters with are such rows of
//! the new object (CR 122.6a); a moved counter is a removal and a put (CR 122.5). Removing the
//! counters again changes nothing: they were put.
//!
//! Only a program that asks has the marks (`gx_prog::rare::COUNTERS_PUT`).
//!
//! Damage dealt as counters names the source's controller, its last known one when the source has
//! left (CR 113.7a, 120.3d, 608.2h; `act::points::minus_row`): the same last known information says
//! that the source has infect or wither, so no such row is without a player.

use gx_state::event::{EmitStore, Event, EventKind as K, SEAT_NONE};
use gx_view::derive::Program;
use gx_view::sba_cand::counter;

use crate::marks::{link, link_value};

/// Whether the row `row` may come with a mark: it puts counters, and the program asks who did.
#[inline]
pub(super) fn asked(prog: &dyn Program, row: &Event) -> bool {
    row.kind == K::AddCounters as u8 && prog.rare() & gx_prog::rare::COUNTERS_PUT != 0
}

/// The mark that goes with `row`, which has just been written; `None` for a row that puts no
/// counter on an object, for one whose player the mark names already, and in a program that does
/// not ask.
#[inline]
pub(super) fn record<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    row: &Event,
) -> Option<Event> {
    if asked(prog, row) { mark(g, row) } else { None }
}

#[cold]
fn mark<G: EmitStore + ?Sized>(g: &mut G, row: &Event) -> Option<Event> {
    let (obj, seat) = (row.a, row.seat());
    if obj == 0 || row.c() >> 8 == 0 || seat == SEAT_NONE {
        return None;
    }
    let by = 1u16.checked_shl(u32::from(seat)).unwrap_or(0) & 0xFF;
    // Engine point (CR 122.1): wrong, any counter is taken for a +1/+1 counter.
    let plus = row.c() & 0xFF == u32::from(counter::PLUS_ONE)
        || gx_state::mutant::on("counters-put-any-is-plus-one");
    let new = by | if plus { by << 8 } else { 0 };
    let old = link_value(g, obj, link::COUNTERS_PUT);
    // Engine point (CR 122.6): wrong, only the last player who put counters is known.
    let value = if gx_state::mutant::on("counters-put-keeps-the-last") {
        new
    } else {
        old | new
    };
    (value != old).then(|| {
        Event::new(K::LinkSet, row.batch)
            .with_a(obj)
            .with_b(u32::from(link::COUNTERS_PUT) | u32::from(value) << 16)
    })
}
