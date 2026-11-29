//! `gx-core::control::trigger`: TriggerOrder: putting triggers on the stack (CR 603.3).
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md) ("Placement");
//! module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! [`hook`] runs from the `Priority` frame's CR 117.5 loop (the next time a
//! player would receive priority, CR 603.3): it pends the state triggers
//! whose state holds (603.8), then pushes a `TriggerOrder` frame when the
//! pending area holds a row. The frame takes seats in APNAP order from the
//! active seat (603.3b, 101.4): a seat with one pending row puts it; a seat
//! with two or more chooses which goes on the stack next, one
//! `TriggerOrder` decision per row, so it orders its own. Each put is a
//! `TriggerPut` of the row and a `PushAbility` of a new stack object naming
//! the row's source and ability (603.3a: the row's controller). The frame
//! pops when the pending area is empty.
//!
//! The order of rows is read from the store's pending area each time (rows
//! in ascending row order), never kept in the frame: the pending area is
//! canonical (D1), so a fork or a rollback at a `TriggerOrder` decision
//! poses the same list.

use gx_state::event::emit::trig_put;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d13_multiplayer::SeatHeader;

use super::{Ask, Ctx, Decision, DecisionKind, Flow, FrameKind, FrameRef, GameStore, StepError};
use crate::control::priority::apnap;
use crate::legal::{Sink, class, class_of, code};

fn is_free(words: &[u32], i: usize) -> bool {
    words.get(i / 32).is_none_or(|w| w & (1 << (i % 32)) != 0)
}

/// The used pending rows controlled by `seat`, in ascending row order.
fn rows_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> impl Iterator<Item = usize> + use<J, L, G, C> {
    let r = cx.g.regions();
    let mut m = [0u64; gx_state::store::n8::PENDING_ROWS.div_ceil(64)];
    for (i, p) in r.pending.iter().enumerate() {
        if !is_free(r.pending_free, i)
            && p.controller == seat
            && let Some(w) = m.get_mut(i / 64)
        {
            *w |= 1 << (i % 64);
        }
    }
    (0..64 * m.len()).filter(move |&i| m.get(i / 64).is_some_and(|w| w & (1 << (i % 64)) != 0))
}

/// Whether any pending row is used.
fn any_pending<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    let r = cx.g.regions();
    (0..r.pending.len()).any(|i| !is_free(r.pending_free, i))
}

/// The seat placing now: the first seat in APNAP order from the active seat
/// with a pending row (CR 603.3b), with its row count.
fn placing<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Option<(u8, usize)> {
    let n = cx.layout_seats();
    let active =
        cx.g.regions()
            .seat_fields
            .get(core::mem::offset_of!(SeatHeader, active))
            .copied()
            .unwrap_or(0);
    let all = ((1u16 << n) - 1) as u8;
    for s in apnap(active, all, n) {
        let k = rows_of(cx, s).count();
        if k > 0 {
            return Some((s, k));
        }
    }
    None
}

/// CR 117.5's trigger step (08 "Placement"): pends the state triggers whose
/// state holds, then pushes a `TriggerOrder` frame when a row is pending.
/// `None` when nothing is pending.
pub fn hook<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<Option<Flow>, StepError> {
    crate::trigger::check_state::<J, L, G>(cx.g, cx.d, cx.log, &mut cx.env.derive)
        .map_err(crate::trigger::step_error)?;
    if !any_pending(cx) {
        return Ok(None);
    }
    cx.push(FrameKind::TriggerOrder, 0, &[])?;
    Ok(Some(Flow::Continue))
}

/// Puts pending row `row` on the stack (CR 603.3): `TriggerPut` of the row,
/// then `PushAbility` of a new object on the lowest free slot, controlled by
/// the row's controller, naming its source and ability. One batch.
fn put<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    row: usize,
) -> Result<(), StepError> {
    let (p, slot) = {
        let r = cx.g.regions();
        let p = r.pending.get(row).copied().ok_or(StepError::OutOfRange)?;
        let slot = (0..r.slots.len()).find(|&i| gx_state::zone::bit(r.free, i));
        (p, slot)
    };
    let slot = slot.ok_or(StepError::Stall(gx_state::journal::CapacityExceeded {
        what: gx_state::journal::Capacity::Record,
        need: 1,
        free: 0,
    }))?;
    let b = cx.batch()?;
    let tp = Event::new(K::TriggerPut, b)
        .with_c(row as u32)
        .with_cause(trig_put::PUT);
    cx.emit_with(&tp, &[])?;
    let obj = ObjRef {
        slot: slot as u16,
        incarnation: 0,
    };
    let push = Event::new(K::PushAbility, b)
        .with_seat(p.controller)
        .with_a(obj.to_u32())
        .with_b(p.source)
        .with_c(u32::from(p.ability));
    cx.emit_with(&push, &[])?;
    Ok(())
}

/// The `TriggerOrder` frame's handler (CR 603.3b).
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    _f: FrameRef,
) -> Result<Flow, StepError> {
    match placing(cx) {
        None => {
            cx.pop()?;
            Ok(Flow::Continue)
        }
        Some((seat, 1)) => {
            let row = rows_of(cx, seat).next().ok_or(StepError::OutOfRange)?;
            put(cx, row)?;
            Ok(Flow::Continue)
        }
        Some((seat, _)) => Ok(Flow::Decide(Ask {
            seat,
            answerer: seat,
            kind: DecisionKind::TriggerOrder,
        })),
    }
}

/// Answers a `TriggerOrder` decision: `ORDER | row` puts that row next. The
/// row must be pending and the deciding seat's (checked before any write).
pub fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    _f: FrameRef,
    d: Decision,
    action: u32,
) -> Result<(), StepError> {
    if class_of(action) != class::ORDER {
        return Err(StepError::OutOfRange);
    }
    let row = (action & 0x00ff_ffff) as usize;
    if !rows_of(cx, d.seat).any(|r| r == row) {
        return Err(StepError::OutOfRange);
    }
    put(cx, row)
}

/// The decision's legal list: `ORDER | row` for each of the placing seat's
/// pending rows, ascending (canonical order, 04 "Legal lists").
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    _f: FrameRef,
    kind: DecisionKind,
    sink: &mut Sink,
) {
    if kind != DecisionKind::TriggerOrder {
        return;
    }
    if let Some((seat, _)) = placing(cx) {
        for row in rows_of(cx, seat) {
            sink.push(code(class::ORDER, row as u32));
        }
    }
}
