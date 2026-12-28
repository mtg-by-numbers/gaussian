//! `gx-core::act::tally::worn`: what is on a permanent as it dies, for a watch over the modified
//! creatures that died (CR 700.4, 700.9, 608.2h).
//!
//! Read before the batch is written, while its counters and what is attached to it still are.
//!
//! Cost: a program without such a watch pays one test a watch and death.

use gx_prog::filter::{Candidate, atom::worn};
use gx_state::store::d01_store_identity_zones::{CounterCell, Slot};
use gx_view::{chars, derive};

/// The [`worn`] bits of the live permanent in slot `si`, 0 when no watch of the program asks.
pub(super) fn as_it_died(
    prog: &dyn derive::Program,
    view: &derive::View<'_>,
    store: (&[Slot], &[CounterCell]),
    si: usize,
) -> u8 {
    let Some(w) = { prog.history_watches().iter() }.find(|w| w.filter.reads_worn()) else {
        return 0;
    };
    // Engine point (wrong, CR 700.9): every creature that dies was modified.
    if gx_state::mutant::on("dead-creature-was-modified") {
        return worn::MODIFIED;
    }
    // CR 700.9: an Aura makes it modified only for the player who controls both.
    let you = chars::get(view, si).map_or(0, |e| e.controller());
    let mut c = Candidate::default();
    chars::fill_worn(&mut c, &w.filter, (view, prog), store, (si, you));
    c.worn
}
