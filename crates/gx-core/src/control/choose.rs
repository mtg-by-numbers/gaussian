//! `gx-core::control::choose`: Choose: every player choice inside a frame.
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! A `Choose` frame is pushed above the frame that needs the choice (its
//! `dest`) and poses one decision per pick: choose `min` to `max` of a set,
//! one object per action, so search branches stay dense integers (04
//! "Decisions"). Each pick is delivered to the destination frame at once
//! ([`deliver`]); the destination keeps whatever it needs (the cleanup
//! discard moves the card in the step's batch, CR 514.1). With
//! [`Spec::apnap`] every live seat chooses in turn, in APNAP order from
//! `seat` (CR 101.4); a seat that has left is passed over (800.4h).
//!
//! The legal list, in canonical (ascending code) order: one
//! `CHOOSE | slot` per candidate by slot, then `DONE` once `min` picks are
//! made. A yes-or-no choice is `CHOOSE | 0` (no) and `CHOOSE | 1` (yes).
//! With fewer candidates than `min`, the seat picks every one it can
//! (CR 101.3, as much as possible).
//!
//! The frame keeps the APNAP round's first seat in its first reserve byte;
//! 04-frame-choose.toml names no field for it (handoff, doc conflicts).
//! `filter` is unused until gx-prog filters have an evaluator.

use core::mem::offset_of;

use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::{FrameChoose, FrameHeader};
use gx_state::zone;

use super::{
    Ask, Ctx, Decision, DecisionKind, Flow, FrameKind, FrameRef, GameStore, StepError, priority,
    step,
};
use crate::legal::{Sink, arg_of, class, class_of, code};

const H: usize = FrameHeader::SIZE;
const CKIND: usize = offset_of!(FrameChoose, ckind);
const SEAT: usize = offset_of!(FrameChoose, seat);
const MIN: usize = offset_of!(FrameChoose, min);
const MAX: usize = offset_of!(FrameChoose, max);
const DEST: usize = offset_of!(FrameChoose, dest);
const REG: usize = offset_of!(FrameChoose, reg);
const PICKED: usize = offset_of!(FrameChoose, picked);
const START: usize = offset_of!(FrameChoose, reserve);

/// Choice kinds (the low nibble of `ckind`).
pub mod kind {
    /// Cards in the chooser's hand (CR 514.1, 701.9).
    pub const HAND: u8 = 0;
    /// Permanents the chooser controls (CR 701.21).
    pub const PERMANENT: u8 = 1;
    /// Yes or no (an optional action, "you may").
    pub const YES_NO: u8 = 2;
}

/// `ckind` bit: every live seat chooses, in APNAP order.
pub const APNAP: u8 = 0x80;

/// What to choose and who chooses.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Spec {
    /// A [`kind`] constant.
    pub kind: u8,
    /// The chooser, or the first seat of an APNAP round.
    pub seat: u8,
    /// Fewest picks per seat.
    pub min: u8,
    /// Most picks per seat.
    pub max: u8,
    /// Every live seat chooses in APNAP order from `seat`.
    pub apnap: bool,
    /// Byte offset of the frame that receives each pick.
    pub dest: u16,
    /// Destination register in that frame.
    pub reg: u8,
}

/// One delivered answer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pick {
    /// A chosen object.
    Obj(ObjRef),
    /// Yes (`true`) or no.
    YesNo(bool),
}

/// Pushes a `Choose` frame for `spec`.
pub fn push<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &Spec,
) -> Result<u16, StepError> {
    let mut body = [0u8; FrameChoose::SIZE - H];
    let ck = spec.kind & 0x0f | if spec.apnap { APNAP } else { 0 };
    let fields = [
        (CKIND, ck),
        (SEAT, spec.seat),
        (MIN, spec.min),
        (MAX, spec.max),
        (REG, spec.reg),
        (START, spec.seat),
    ];
    for (at, v) in fields {
        if let Some(b) = body.get_mut(at - H) {
            *b = v;
        }
    }
    if let Some(b) = body.get_mut(DEST - H..DEST - H + 2) {
        b.copy_from_slice(&spec.dest.to_le_bytes());
    }
    cx.push(FrameKind::Choose, 0, &body)
}

/// Whether slot `i` is a candidate of `k` for `seat`.
fn candidate<G: EmitStore>(g: &mut G, k: u8, seat: u8, i: usize) -> bool {
    let r = g.regions();
    let Some(s) = r.slots.get(i) else {
        return false;
    };
    match k {
        kind::HAND => s.zone == zone::hand(seat as usize),
        kind::PERMANENT => s.zone == zone::battlefield(r.n) && s.controller() == seat,
        _ => false,
    }
}

fn slots<G: EmitStore>(g: &mut G) -> usize {
    g.regions().slots.len()
}

/// Candidates left for the seat.
fn count<G: EmitStore>(g: &mut G, k: u8, seat: u8) -> usize {
    if k == kind::YES_NO {
        return 2;
    }
    (0..slots(g)).filter(|&i| candidate(g, k, seat, i)).count()
}

fn byte<G: EmitStore>(g: &mut G, at: usize) -> u8 {
    g.regions().frames.get(at).copied().unwrap_or(0)
}

/// The `Choose` frame's handler: the next pick's decision, or the seat is
/// done (its picks made, or no candidate left) and the next APNAP seat
/// chooses, or the frame pops.
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let ck = byte(cx.g, at + CKIND);
    let seat = byte(cx.g, at + SEAT);
    let picked = byte(cx.g, at + PICKED);
    let max = byte(cx.g, at + MAX);
    let live = cx.live_mask();
    let present = (u32::from(live) >> seat) & 1 != 0;
    if present && picked < max && count(cx.g, ck & 0x0f, seat) > 0 {
        return Ok(Flow::Decide(Ask {
            seat,
            answerer: seat,
            kind: DecisionKind::Choose,
        }));
    }
    if ck & APNAP != 0 {
        let start = byte(cx.g, at + START);
        let n = cx.seats();
        let next = priority::next_live(seat, live, n);
        let wrapped = apnap_done(start, seat, next, n);
        if !wrapped {
            cx.set(at + SEAT, 1, next as u64)?;
            cx.set(at + PICKED, 1, 0)?;
            return Ok(Flow::Continue);
        }
    }
    cx.pop()?;
    Ok(Flow::Continue)
}

/// Whether moving from `seat` to `next` passes the round's first seat.
fn apnap_done(start: u8, seat: u8, next: u8, n: usize) -> bool {
    let rel = |s: u8| (s as usize + n - start as usize) % n.max(1);
    next == seat || rel(next) <= rel(seat)
}

/// Hands a pick to the destination frame. The `Step` frame (cleanup
/// discard) and the `Game` frame (mulligan bottoming) receive picks; every other destination is `Unbuilt`.
pub fn deliver<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dest: u16,
    seat: u8,
    _reg: u8,
    pick: Pick,
) -> Result<(), StepError> {
    let d = cx.frame(dest).ok_or(StepError::BadFrame(dest))?;
    match (d.kind, pick) {
        (FrameKind::Step, Pick::Obj(o)) => step::receive(cx, d, seat, o),
        (FrameKind::Game, Pick::Obj(o)) => super::game::receive(cx, seat, o),
        (other, _) => Err(StepError::Unbuilt(other)),
    }
}

/// Answers a choice: `DONE` ends the seat's picks; `CHOOSE | x` delivers
/// the object in slot `x` (or yes/no) and counts the pick.
pub fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    d: Decision,
    action: u32,
) -> Result<(), StepError> {
    let at = f.at as usize;
    let max = byte(cx.g, at + MAX);
    match class_of(action) {
        class::DONE => return cx.set(at + PICKED, 1, max as u64),
        class::CHOOSE => {}
        _ => return Err(StepError::OutOfRange),
    }
    let k = byte(cx.g, at + CKIND) & 0x0f;
    let x = arg_of(action);
    let pick = if k == kind::YES_NO {
        Pick::YesNo(x != 0)
    } else {
        let r = cx.g.regions();
        let s = r.slots.get(x as usize).ok_or(StepError::OutOfRange)?;
        Pick::Obj(ObjRef {
            slot: x as u16,
            incarnation: s.incarnation,
        })
    };
    let dest = cx.read(at + DEST, 2) as u16;
    let reg = byte(cx.g, at + REG);
    deliver(cx, dest, d.seat, reg, pick)?;
    let picked = byte(cx.g, at + PICKED);
    cx.set(at + PICKED, 1, picked.saturating_add(1) as u64)
}

/// The choice's legal list in canonical order (see the module docs).
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    dk: DecisionKind,
    sink: &mut Sink,
) {
    let g = &mut *cx.g;
    if dk != DecisionKind::Choose {
        return;
    }
    let at = f.at as usize;
    let k = byte(g, at + CKIND) & 0x0f;
    let seat = byte(g, at + SEAT);
    if k == kind::YES_NO {
        if sink.push(code(class::CHOOSE, 0)) {
            sink.push(code(class::CHOOSE, 1));
        }
        return;
    }
    for i in 0..slots(g) {
        if candidate(g, k, seat, i) && !sink.push(code(class::CHOOSE, i as u32)) {
            return;
        }
    }
    if byte(g, at + PICKED) >= byte(g, at + MIN) {
        sink.push(code(class::DONE, 0));
    }
}
