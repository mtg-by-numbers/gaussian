//! `gx-core::control::priority`: Priority, pass counter, apply_run (CR 117, 732).
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//! Rules: [116, 117](../../../../docs/rules/116-117-special-actions-priority.md); APNAP from [13](../../../../docs/hld/13-multiplayer.md).
//!
//! The `Priority` frame runs CR 117.5's loop, then poses the holder's
//! decision:
//!
//! 1. With the frame's loop-done flag clear: set it, then run the SBA hook
//!    and the trigger-placing hook ([`before_priority`]; both stubs until
//!    the `Sba` and `TriggerOrder` frames land, which they push).
//! 2. A holder that has left the game hands priority on (800.4).
//! 3. When the pass counter reaches the live seat count (117.4): with an
//!    empty stack the frame pops and the step ends (500.2); otherwise the
//!    counter resets and a `Resolve` frame is pushed for the top object.
//! 4. Otherwise a `Priority` decision for the holder (the store header's
//!    `priority` byte, written by `PriorityTo`).
//!
//! A pass adds one to the counter and moves priority to the next live seat
//! in turn order (117.3d). The counter is kept as passes, never a per-seat
//! set, so a seat that leaves just lowers the live count (04 "Decisions").

use core::mem::offset_of;

use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::{FrameHeader, FramePriority, FrameResolve};
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone;

use super::{Ask, Ctx, Decision, DecisionKind, Flow, FrameKind, FrameRef, GameStore, StepError};
use crate::legal::{Sink, class, class_of, code};

const H: usize = FrameHeader::SIZE;
const PASSES: usize = offset_of!(FramePriority, passes);
const LIVE: usize = offset_of!(FramePriority, live);
const FLAGS: usize = offset_of!(FramePriority, flags);
const HOLDER: usize = offset_of!(SeatHeader, priority);

/// `Priority` frame flag bits (04-frame-priority.toml `flags`).
pub mod flag {
    /// CR 117.5's loop has run since the last action or resolution.
    pub const LOOP_DONE: u8 = 1;
}

/// The seats in APNAP order from `start` (CR 101.4; 13 "APNAP"): turn order
/// from `start`, seats not in `live` left out. A rotate and a mask.
pub fn apnap(start: u8, live: u8, n: usize) -> impl Iterator<Item = u8> {
    (0..n)
        .map(move |k| ((start as usize + k) % n.max(1)) as u8)
        .filter(move |&s| live & (1 << s) != 0)
}

/// The first live seat at or after `from` in turn order, or `from` when
/// none is live.
pub fn first_live(from: u8, live: u8, n: usize) -> u8 {
    apnap(from, live, n).next().unwrap_or(from)
}

/// The next live seat after `from` in turn order (CR 117.3d), or `from`.
pub fn next_live(from: u8, live: u8, n: usize) -> u8 {
    let after = ((from as usize + 1) % n.max(1)) as u8;
    first_live(after, live, n)
}

/// The priority holder (the store header's `priority` byte, CR 117.3).
pub fn holder<G: EmitStore>(g: &mut G) -> u8 {
    g.regions().seat_fields.get(HOLDER).copied().unwrap_or(0)
}

/// Pushes a `Priority` frame with the counter at zero, the live seats
/// recorded, and gives priority to `to` (`PriorityTo` only when the holder
/// changes; CR 117.3a, 117.3b).
pub fn push<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    to: u8,
) -> Result<u16, StepError> {
    if holder(cx.g) != to {
        give(cx, to)?;
    }
    let mut body = [0u8; FramePriority::SIZE - H];
    let live = cx.live_mask();
    if let Some(b) = body.get_mut(LIVE - H) {
        *b = live;
    }
    cx.push(FrameKind::Priority, 0, &body)
}

fn give<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    to: u8,
) -> Result<(), StepError> {
    let b = cx.batch()?;
    cx.emit_with(&Event::new(K::PriorityTo, b).with_seat(to), &[])?;
    Ok(())
}

/// CR 117.5, run before each priority: SBAs (704.3), then triggered
/// abilities put on the stack (603.3), repeated until neither happens.
/// **Stub hooks:** returns `None` (nothing to do) until the `Sba` and
/// `TriggerOrder` frames land; then it pushes the `Sba` frame and returns
/// `Some(Flow::Continue)`. The loop-done flag is already set, so once those
/// frames pop, the decision follows.
pub fn before_priority<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<Option<Flow>, StepError> {
    if let Some(flow) = sba_hook(cx)? {
        return Ok(Some(flow));
    }
    trigger_hook(cx)
}

/// Hook into the `Sba` frame (09 "Flow"): stub, no SBA is checked yet.
fn sba_hook<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    _cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<Option<Flow>, StepError> {
    Ok(None)
}

/// Hook into the `TriggerOrder` frame (08): stub, no trigger is pending yet.
fn trigger_hook<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    _cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<Option<Flow>, StepError> {
    Ok(None)
}

/// The top object of the stack (CR 117.7, 405.5).
fn stack_top<G: EmitStore>(g: &mut G) -> Option<(ObjRef, u8)> {
    let r = g.regions();
    let slot = *zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).first()?;
    let s = r.slots.get(slot as usize)?;
    Some((
        ObjRef {
            slot,
            incarnation: s.incarnation,
        },
        s.controller(),
    ))
}

/// CR 117.4 with a non-empty stack: the counter resets, the loop runs again
/// after the resolution (117.5) and a `Resolve` frame is pushed for the top
/// object (its handler lands with 05; `step` halts at it until then).
fn resolve_top<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    top: ObjRef,
    ctl: u8,
) -> Result<(), StepError> {
    let at = f.at as usize;
    cx.set(at + PASSES, 1, 0)?;
    cx.set(at + FLAGS, 1, 0)?;
    let mut body = [0u8; FrameResolve::SIZE - H];
    let o = offset_of!(FrameResolve, obj) - H;
    if let Some(b) = body.get_mut(o..o + 4) {
        b.copy_from_slice(&top.to_u32().to_le_bytes());
    }
    if let Some(b) = body.get_mut(offset_of!(FrameResolve, ctl) - H) {
        *b = ctl;
    }
    cx.push(FrameKind::Resolve, 0, &body)?;
    Ok(())
}

/// The `Priority` frame's handler (CR 117.4, 117.5, 500.2).
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let fl = cx.read(at + FLAGS, 1) as u8;
    if fl & flag::LOOP_DONE == 0 {
        cx.set(at + FLAGS, 1, (fl | flag::LOOP_DONE) as u64)?;
        return Ok(before_priority(cx)?.unwrap_or(Flow::Continue));
    }
    let live = cx.live_mask();
    let n = cx.seats();
    let h = holder(cx.g);
    if (u32::from(live) >> h) & 1 == 0 {
        give(cx, next_live(h, live, n))?;
        return Ok(Flow::Continue);
    }
    let passes = cx.read(at + PASSES, 1) as u32;
    if passes >= live.count_ones() {
        match stack_top(cx.g) {
            Some((top, ctl)) => resolve_top(cx, f, top, ctl)?,
            None => cx.pop()?,
        }
        return Ok(Flow::Continue);
    }
    Ok(Flow::Decide(Ask {
        seat: h,
        answerer: h,
        kind: DecisionKind::Priority,
    }))
}

/// Answers a priority decision. Pass (CR 117.3d): the counter rises by one
/// and priority moves to the next live seat in turn order. Every other
/// action class is not offered yet.
pub fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    d: Decision,
    action: u32,
) -> Result<(), StepError> {
    if class_of(action) != class::PASS {
        return Err(StepError::OutOfRange);
    }
    let at = f.at as usize;
    let passes = cx.read(at + PASSES, 1) as u8;
    cx.set(at + PASSES, 1, passes.saturating_add(1) as u64)?;
    let live = cx.live_mask();
    let n = cx.seats();
    give(cx, next_live(d.seat, live, n))
}

/// The priority decision's legal list in canonical order: pass only, which
/// is always entry 0 (CR 117.3d). Casting, activating and special actions
/// come with `cast_cand` (05).
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    _cx: &mut Ctx<'_, '_, J, L, G, C>,
    _f: FrameRef,
    kind: DecisionKind,
    sink: &mut Sink,
) {
    if kind == DecisionKind::Priority {
        sink.push(code(class::PASS, 0));
    }
}
