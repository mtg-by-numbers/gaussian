//! The this-turn tally reads (CR 500.4): `GET_TALLY`'s and the trigger row
//! [`gx_prog::spell::cond::TURN_HISTORY`]'s, one reader for both, so a
//! condition tests the same number when its event occurs and again as the
//! ability resolves (CR 603.4).
//!
//! An id is a seat's `history` row index; with
//! [`gx_prog::spell::tally::EVERY_SEAT`] the row is summed over every seat of
//! the game, a seat that left included ("a creature died this turn" counts a
//! creature whatever its owner did since, CR 700.4, 800.4a).

use gx_prog::spell::tally::EVERY_SEAT;
use gx_state::event::{EmitStore, tally};

/// Tally `id` for seat `s` (or every seat's sum, saturating), `None` for an
/// id the row does not hold or a seat out of range.
pub(crate) fn read<G: EmitStore + ?Sized>(g: &mut G, s: usize, id: u16) -> Option<u32> {
    let every = id & EVERY_SEAT != 0;
    let i = usize::from(id & !EVERY_SEAT);
    if i >= tally::COUNT {
        return None;
    }
    let n = super::seats(g);
    let rows = &g.regions().history;
    // Engine point: the every-seat sum read as the named seat's row alone
    // ("a creature died" counted for one owner only).
    if !every || gx_state::mutant::on("turn-history-one-seat") {
        return rows
            .get(s)
            .and_then(|row| row.get(i))
            .map(|&v| u32::from(v));
    }
    Some(
        rows.iter()
            .take(n)
            .filter_map(|row| row.get(i))
            .fold(0u32, |a, &v| a.saturating_add(u32::from(v))),
    )
}
