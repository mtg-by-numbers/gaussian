//! "Whenever you get energy" (CR 107.14, 122.1, 603.2): the test of a
//! `GetsEnergy` row against the `AddCounters` row it is keyed on.
//!
//! The entry's qualifier is the seat counter id, which an object's counter of
//! the same id also has (`gx-view::trig_index`), so the test here tells them
//! apart: a seat counter row names no object. Only counters put on a seat are
//! heard; paying energy is a removal and never reaches the row.

use super::super::event_seat;
use super::seat_ok;
use gx_state::event::Event;
use gx_state::event::counter::ENERGY;
use gx_view::derive::Source;

/// Whether `ev`, an `AddCounters` row, is a player getting at least one energy
/// counter, and that player stands in relation `rel` to the controller `ctl`
/// of the row's ability.
pub(super) fn gets<G: Source + ?Sized>(g: &G, rel: u8, ev: &Event, ctl: u8) -> bool {
    // Engine point (CR 122.1): an object's counter of the energy id counts.
    let seat_row = ev.a == 0 || gx_state::mutant::on("energy-trigger-hears-object-counter");
    let id = (ev.c() & 0xff) as u8;
    // A row that puts nothing is no getting (CR 603.2).
    seat_row && id == ENERGY && ev.c() >> 8 != 0 && seat_ok(rel, event_seat(g, ev), ctl)
}
