//! `gx-core::control::replace::entry::placing`: the owner of a library says which of the cards that go to one end of
//! it at one time goes next (CR 401.4; the rows: `act::placed`).
//!
//! The question is the one about an Aura's host, its options the cards. The first card picked goes first, so of cards
//! put on top the last one ends up on top. Nobody else is told the order (`gx-server` tells the moves of one batch into
//! a library in no order of the game).

use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::{Ctx, FrameRef, GameStore, Off, StepError, load, packed, step_error};
use crate::act::placed;
use crate::legal::operand::OBJECT_BASE;
use crate::replace::{self as repl, Rows};

/// The cards that wait with the marker at row `row` of `f` for the same end of the same library, itself included, as
/// target operands, until `each` answers false. Returns how many it saw: none when its card goes elsewhere now.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    mut each: impl FnMut(u32) -> bool,
) -> usize {
    // The rows of a packed frame are read from its start on: all of them once.
    let mut held = [Event::ZERO; repl::MAX_ROWS];
    let Some((_, k)) = super::super::batch_rows(cx.g, f, &mut held) else {
        return 0;
    };
    let rows = held.get(..k).unwrap_or(&[]);
    let Some(me) = rows.get(row) else {
        return 0;
    };
    let to = placed::goes(rows.iter().copied(), me);
    let mut n = 0;
    for ev in rows {
        if to.is_none() || !placed::is(ev) || ev.seat() != me.seat() {
            continue;
        }
        if placed::goes(rows.iter().copied(), ev) != to {
            continue;
        }
        n += 1;
        if !each(OBJECT_BASE + u32::from(ObjRef::from_u32(ev.b).slot)) {
            break;
        }
    }
    n
}

/// Drops row `row` of `f` with no question when it is a marker whose card is alone, or goes elsewhere. Whether it did.
pub(super) fn settled<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
) -> Result<bool, StepError> {
    if !placed::is(&packed::any_row(cx.g, f, &Off::at(G::SLOTS), row)) {
        return Ok(false);
    }
    // Engine point (CR 401.4, wrong): they go in the order of the batch, and nobody is asked.
    if list(cx, f, row, |_| true) > 1 && !gx_state::mutant::on("library-order-unasked") {
        return Ok(false);
    }
    super::entry_drop(cx, f, row)?;
    Ok(true)
}

/// The card `value`, a target operand, goes next: its move is put in front of the others that wait with row `row`.
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    value: u32,
) -> Result<(), StepError> {
    let mut rows = repl::take_rows(&mut cx.env.derive.work)
        .map_err(|e| step_error(crate::act::ActError::Replace(e), f))?;
    let out = answer_with(cx, (f, row), value, &mut rows);
    cx.env.derive.work.put_repl(rows.into_buf());
    out
}

fn answer_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, row): (FrameRef, usize),
    value: u32,
    rows: &mut Rows<'_>,
) -> Result<(), StepError> {
    let bad = StepError::BadFrame(f.at);
    let (batch, cursor) = load(cx, f, rows)?;
    let me = *rows.rows().get(row).ok_or(bad)?;
    let to = placed::goes(rows.rows().iter().copied(), &me);
    let waits = |all: &[Event], ev: &Event| {
        let mut marks = all
            .iter()
            .filter(|m| placed::is(m) && m.seat() == me.seat());
        ev.kind == K::ZoneMove as u8 && Some(ev.c()) == to && marks.any(|m| m.b == ev.a)
    };
    let first = rows
        .rows()
        .iter()
        .position(|e| waits(rows.rows(), e))
        .ok_or(bad)?;
    // What is revealed is revealed before any of them moves (CR 400.7, 701.20a).
    let mut into = first;
    for i in first..rows.n {
        let ev = *rows.rows().get(i).ok_or(bad)?;
        let of = |m: &Event| placed::is(m) && m.seat() == me.seat() && m.b == ev.a;
        if ev.kind == K::Reveal as u8 && rows.rows().iter().any(of) {
            rows.lift(i, into);
            into += 1;
        }
    }
    // They stand together whatever is picked: where they are beside other moves says nothing of their order.
    let mut end = into;
    for i in first..rows.n {
        let ev = *rows.rows().get(i).ok_or(bad)?;
        if waits(rows.rows(), &ev) {
            rows.lift(i, end);
            end += 1;
        }
    }
    let slot = value.wrapping_sub(OBJECT_BASE);
    let picked = |e: &Event| waits(rows.rows(), e) && u32::from(ObjRef::from_u32(e.a).slot) == slot;
    let from = rows.rows().iter().position(picked).ok_or(bad)?;
    let card = rows.rows().get(from).ok_or(bad)?.a;
    rows.lift(from, into);
    let of = |e: &Event| placed::is(e) && e.b == card;
    let mark = rows.rows().iter().position(of).ok_or(bad)?;
    rows.remove(mark);
    super::put_back(cx, f, rows, (batch, cursor), false)
}
