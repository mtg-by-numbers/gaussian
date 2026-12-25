//! `gx-core::control::replace::entry::price`: the life a permanent's own text lets its controller pay
//! as it enters, without which it enters tapped (CR 614.1c,
//! 614.12a, 119.4, 118.12).
//!
//! The mark holds the amount in its operand. It is asked before phase 1 runs on the entering, so the life
//! lost meets the replacements of a loss of life like any other payment, and only when it is made. It is
//! asked only while the player can pay (CR 119.4, 119.8), what they pay for another permanent of the
//! batch taken off: two such lands that enter together are asked one after the other. Paying puts the
//! `LoseLife` row in the mark's place, its source the permanent; declining, or not being able to pay,
//! enters it tapped.
//!
//! Design: [07-replacement.md](../../../../../../docs/hld/07-replacement.md).

use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::{Ctx, FrameRef, GameStore, Off, StepError, act, load, step_error};
use super::{frame_row, put_back};
use crate::replace::{self as repl, Rows, result};

/// Whether `seat` can pay what the mark at `row` of `f` asks (CR 119.4, 119.8), after what the batch
/// takes from it already.
pub(super) fn payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    seat: u8,
) -> bool {
    // Engine point (CR 119.4): wrong, it is asked whatever the player's life.
    if gx_state::mutant::on("enter-price-asked-at-any-life") {
        return true;
    }
    let o = Off::at(G::SLOTS);
    let k = cx.read(f.at as usize + o.count(), 2) as usize;
    let mut n = frame_row(cx, f, &o, row).c();
    // Engine point (CR 119.4): wrong, the life paid for another permanent counts as still there.
    for i in (0..k).filter(|_| !gx_state::mutant::on("enter-price-forgets-the-other")) {
        let ev = frame_row(cx, f, &o, i);
        if ev.event_kind() == Some(K::LoseLife) && ev.seat() == seat {
            n = n.saturating_add(ev.b);
        }
    }
    super::super::super::pay::can_pay_life(cx, seat, i32::try_from(n).unwrap_or(i32::MAX))
}

/// Settles the mark at `row` of `f`: `pays`, `seat` loses the life; else the permanent enters tapped.
pub(super) fn settle<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    (seat, pays): (u8, bool),
) -> Result<(), StepError> {
    let mut rows = repl::take_rows(&mut cx.env.derive.work)
        .map_err(|e| step_error(act::ActError::Replace(e), f))?;
    let out = settle_with(cx, f, row, (seat, pays), &mut rows);
    cx.env.derive.work.put_repl(rows.into_buf());
    out
}

fn settle_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    (seat, pays): (u8, bool),
    rows: &mut Rows<'_>,
) -> Result<(), StepError> {
    let at = load(cx, f, rows)?;
    let bad = || StepError::BadFrame(f.at);
    let mark = *rows.rows().get(row).ok_or_else(bad)?;
    // While the own effects of the batch wait for the order the answered mark stays, so that phase 1
    // does not ask again; `chosen::settled` takes it out (CR 614.5).
    if rows.result & result::OWN_DEFERRED != 0 {
        let done = mark.with_b(u32::from(mark.b as u16) | u32::from(!pays) << 16);
        crate::act::entering::insert(rows, row + 1, done)
            .map_err(|e| step_error(act::ActError::Replace(e), f))?;
    }
    // Engine points: wrong, the life is not lost (CR 119.4); the permanent enters untapped though
    // nothing was paid (CR 614.1c).
    if pays && !gx_state::mutant::on("enter-price-not-lost") {
        *rows.ev.get_mut(row).ok_or_else(bad)? =
            Event::lose_life(mark.batch, seat, mark.c(), mark.a);
    } else {
        rows.remove(row);
    }
    if !pays && !gx_state::mutant::on("enter-price-declined-untapped") {
        let slot = ObjRef::from_u32(mark.a).slot;
        let moves = |r: &&mut Event| {
            r.event_kind() == Some(K::ZoneMove) && ObjRef::from_u32(r.a).slot == slot
        };
        let mv = rows.ev.iter_mut().take(row).rev().find(moves);
        if let Some(mv) = mv {
            *mv = crate::act::entering::own::entered_tapped(mv);
        }
    }
    put_back(cx, f, rows, at, false)
}
