//! Whose early choices a frame at the `AHEAD` stage asks (CR 101.4, 614.12a): those of one player, whose
//! turn it is among the rows of the batch. The players before them have ordered what applies to their own
//! rows; those after them wait until phase 1 comes to theirs (`replace::apnap::early_turn`).

use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;

use super::super::AHEAD;
use crate::act::entering::chosen::{ahead_pending, pending};
use crate::act::entering::stamps::enters_seat;
use crate::replace::{Rows, TURN};

/// The place `cursor` of an `AHEAD` frame without its [`TURN`] bit: 0, or the row it names plus 1.
pub(in crate::control::replace) const fn place(cursor: usize) -> usize {
    cursor & !TURN
}

/// The first row not final yet of a frame with `cursor`, one at the `AHEAD` stage that saved a place if `ahead`.
pub(in crate::control::replace) const fn first(cursor: usize, ahead: bool) -> usize {
    if ahead { place(cursor) - 1 } else { cursor }
}

/// Whether the `AHEAD` frame with `cursor` stands before all the rows of a player, not at a created token.
pub(in crate::control::replace) const fn is_turn(cursor: usize) -> bool {
    cursor == 0 || cursor & TURN != 0
}

/// Engine point (CR 101.4, wrong): the early choices of all players come first.
pub(super) fn out_of_turn() -> bool {
    gx_state::mutant::on("early-choice-out-of-turn")
}

/// Whether the early mark at row `mark` is one of the player whose rows begin at `cursor`; `k` rows, which
/// `row` reads. A mark of no entering object is.
pub(super) fn belongs<G: EmitStore>(
    g: &mut G,
    (cursor, mark, k): (usize, usize, usize),
    row: impl Fn(&mut G, usize) -> Event,
) -> bool {
    if crate::replace::apnap::choices_first() || out_of_turn() {
        return true;
    }
    let mine = move_of(g, mark, &row).map(|i| {
        let ev = row(g, i);
        enters_seat(g, &ev)
    });
    let turn = (place(cursor).saturating_sub(1)..k).find_map(|i| {
        let ev = row(g, i);
        enters_seat(g, &ev)
    });
    match (mine.flatten(), turn) {
        (Some(mine), Some(turn)) => mine == turn,
        _ => true,
    }
}

/// The row of the move that brings the object of the mark at row `mark`, which `row` reads.
fn move_of<G: EmitStore>(
    g: &mut G,
    mark: usize,
    row: &impl Fn(&mut G, usize) -> Event,
) -> Option<usize> {
    let slot = |ev: &Event| ObjRef::from_u32(ev.a).slot;
    let me = slot(&row(g, mark));
    (0..mark).rev().find(|&i| {
        let ev = row(g, i);
        ev.event_kind() == Some(K::ZoneMove) && slot(&ev) == me
    })
}

/// Whether the mark at row `mark`, which `row` reads, is one of a player before the one whose rows begin at
/// `cursor`: its object moves before them. The mark itself can stand behind a token of that player
/// (`replace::rider`).
pub(super) fn earlier<G: EmitStore>(
    g: &mut G,
    (cursor, mark): (usize, usize),
    row: impl Fn(&mut G, usize) -> Event,
) -> bool {
    cursor & TURN != 0 && move_of(g, mark, &row).unwrap_or(mark) + 1 < place(cursor)
}

/// The mark a frame at the `AHEAD` stage with `cursor` still has to ask: the first one of a player before, or the
/// first early one of the player whose rows begin there.
pub(in crate::control::replace) fn open<G: EmitStore>(
    g: &mut G,
    rows: &[Event],
    cursor: usize,
) -> Option<usize> {
    let any = rows.iter().position(pending)?;
    let row = |_: &mut G, i: usize| rows.get(i).copied().unwrap_or(Event::ZERO);
    if earlier(g, (cursor, any), row) {
        return Some(any);
    }
    let mark = rows.iter().position(ahead_pending)?;
    belongs(g, (cursor, mark, rows.len()), row).then_some(mark)
}

/// The cursor of a frame at stage `step` once an answer has made its `n` rows those of `rows`, from row `row` on:
/// the place at the `AHEAD` stage stays at its row (CR 101.4: an earlier player may be asked there).
pub(super) fn moved(step: u16, cursor: usize, (row, n): (usize, usize), rows: &Rows<'_>) -> usize {
    if step != AHEAD || row + 1 >= place(cursor) {
        return cursor;
    }
    (cursor + rows.n).saturating_sub(n)
}

/// The cursor and stage of a frame at stage `step` with `cursor`, once the token its creation row `at` would
/// have made isn't made and the row is gone: what comes behind it is not settled, so phase 1 goes on there.
pub(super) fn unmade(step: u16, cursor: usize, at: usize) -> (u16, usize) {
    // Engine point (CR 616.1g, wrong): the token behind it counts as settled like the one that is gone.
    let kept = gx_state::mutant::on("unmade-token-settles-the-next");
    match step {
        AHEAD if is_turn(cursor) || kept => (step, cursor),
        AHEAD | super::super::CHOOSE => (AHEAD, TURN | (at + 1)),
        _ => (step, 0),
    }
}

/// Whether the `AHEAD` frame with `cursor` stands behind the last of its `n` rows ([`unmade`]).
pub(in crate::control::replace) const fn past(cursor: usize, n: usize) -> bool {
    cursor & TURN != 0 && place(cursor) == n + 1
}
