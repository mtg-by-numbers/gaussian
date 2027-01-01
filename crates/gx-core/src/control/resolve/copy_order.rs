//! The order the copies of a spell go on the stack in (CR 707.10d): `ORDER_COPIES`
//! yields [`ExecError::Order`] with the `n` copies the routine just made, on top of
//! the stack, and the `Resolve` frame has the controller order them with the
//! decision kind of `TriggerOrder`: one pick at a time, which copy goes on the
//! stack next (the first pick lowest, the last on top and resolving first). Design:
//! [11-copy-faces.md](../../../../../docs/hld/11-copy-faces.md).
//!
//! The copies differ only in their targets, so a pick swaps the picked copy's
//! targets with those of the copy at its place: no object moves, and no store
//! layout changes. The frame's `aux` holds `n << 16 | seat << 12 | k`: `k` copies
//! placed, `seat` the player who controls the copies and orders them. With the last
//! one left the stage ends. It ends too once that player has left the game: the
//! copies went with them (CR 800.4a), so nobody has anything left to order.

use super::{AUX, CTL, FLAGS, flag, suspend};
use crate::control::{Ask, Ctx, Decision, DecisionKind, Flow, FrameRef, GameStore, StepError};
use crate::exec::{ExecError, Regs};
use crate::legal::{Sink, class, class_of, code};
use gx_state::event::{Event, EventKind as K, commit_guard, guard, stack_word, undo_guard};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone;

/// The op yielded: the frame keeps its state at the op and poses the picks.
pub(crate) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    regs: &Regs,
    [iter, _]: [u64; 2],
) -> Result<Flow, StepError> {
    let ExecError::Order { pc, n } = e else {
        return Err(StepError::NoGame);
    };
    // CR 707.10d, 112.2: the copies' controller, who need not be the player whose
    // ability resolves; the top of the stack is one of the copies.
    let ctl = cx.read(f.at as usize + CTL, 1) as u8;
    let r = cx.g.regions();
    let seat = zone::segment(r.order, r.zones, r.index, zone::stack(r.n))
        .first()
        .and_then(|&s| r.slots.get(usize::from(s)))
        .map_or(ctl, |s| s.controller());
    let word = u64::from(n.min(0xffff)) << 16 | u64::from(seat & 7) << SEAT_SHIFT;
    suspend(cx, f, regs, pc, [iter, word])?;
    let fl = cx.read(f.at as usize + FLAGS, 1);
    cx.set(f.at as usize + FLAGS, 1, fl | u64::from(flag::ORDERING))?;
    Ok(Flow::Continue)
}

/// Where the seat that orders stands in `aux`, above the copies placed.
const SEAT_SHIFT: u32 = 12;

/// `(n, k)` and the seat that orders, of the stage in progress.
fn state<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> (usize, usize, u8) {
    let w = cx.read(f.at as usize + AUX, 4);
    let k = w & ((1 << SEAT_SHIFT) - 1);
    ((w >> 16) as usize, k as usize, (w >> SEAT_SHIFT & 7) as u8)
}

/// The stage: the controller picks while two or more copies are unplaced; the
/// last one needs no pick, and the op goes on.
pub(crate) fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let (n, k, seat) = state(cx, f);
    // Engine point (CR 800.4a): wrong, a player who left is asked to order copies that are gone.
    let here = cx.live_mask() >> seat & 1 != 0 || gx_state::mutant::on("leaver-orders-the-copies");
    if k + 1 < n && here {
        return Ok(Flow::Decide(Ask {
            seat,
            answerer: seat,
            kind: DecisionKind::TriggerOrder,
        }));
    }
    let fl = cx.read(at + FLAGS, 1);
    cx.set(at + FLAGS, 1, fl & !u64::from(flag::ORDERING))?;
    cx.set(at + AUX, 4, u64::from(crate::exec::copy_order::ORDERED))?;
    Ok(Flow::Continue)
}

/// The legal list: `ORDER | p` for each unplaced copy, `p` its place from the
/// lowest of the `n`, ascending.
pub(crate) fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    kind: DecisionKind,
    sink: &mut Sink,
) {
    if kind != DecisionKind::TriggerOrder {
        return;
    }
    let (n, k, _) = state(cx, f);
    for p in k..n {
        if !sink.push(code(class::ORDER, p as u32)) {
            return;
        }
    }
}

/// Answers a pick: the copy at place `p` goes next, so it and the copy at
/// place `k` trade targets (all or nothing).
pub(crate) fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    _d: Decision,
    action: u32,
) -> Result<(), StepError> {
    let (n, k, _) = state(cx, f);
    let p = (action & 0x00ff_ffff) as usize;
    if class_of(action) != class::ORDER || p < k || p >= n {
        return Err(StepError::OutOfRange);
    }
    if p != k {
        let m = guard::<J, L, G>(cx.g, cx.log).map_err(crate::control::stall)?;
        if let Err(e) = swap(cx, n, (k, p)) {
            undo_guard::<J, L, G>(cx.g, cx.d, cx.log, m)?;
            return Err(e);
        }
        commit_guard::<J, L, G>(cx.g, cx.log, m)
            .map_err(|e| StepError::from(gx_state::event::EmitError::Mark(e)))?;
    }
    let word = cx.read(f.at as usize + AUX, 4);
    cx.set(f.at as usize + AUX, 4, word + 1)
}

/// Writes each copy's targets into the other: the copies are the top `n` of the
/// stack, place 0 the lowest.
fn swap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    n: usize,
    (x, y): (usize, usize),
) -> Result<(), StepError> {
    // Per copy: the object and its target words, read before any write.
    let read = |cx: &mut Ctx<'_, '_, J, L, G, C>, place: usize| {
        let r = cx.g.regions();
        let seg = zone::segment(r.order, r.zones, r.index, zone::stack(r.n));
        let slot = *seg.get(n.checked_sub(1 + place)?)?;
        let s = r.slots.get(usize::from(slot))?;
        let (first, len) = stack_word::run(s.targets_at)?;
        let obj = gx_state::store::ObjRef {
            slot,
            incarnation: s.incarnation,
        };
        let mut words = [0u32; 8];
        for (w, t) in words.iter_mut().zip(r.targets.get(first..first + len)?) {
            *w = t.to_u32();
        }
        Some((obj, words, len))
    };
    let (Some((ox, wx, nx)), Some((oy, wy, ny))) = (read(cx, x), read(cx, y)) else {
        return Err(StepError::OutOfRange);
    };
    if nx != ny || nx > 8 {
        return Err(StepError::OutOfRange);
    }
    let b = cx.batch()?;
    for (o, words) in [(ox, wy), (oy, wx)] {
        for (i, &w) in words.iter().take(nx).enumerate() {
            let ev = Event::new(K::StackWord, b)
                .with_a(o.to_u32())
                .with_b(w)
                .with_c(stack_word::c(stack_word::TARGETS, i as u8, nx as u8));
            cx.emit_with(&ev, &[])?;
        }
    }
    Ok(())
}
