//! `gx-core::control::choose::role`: what a pick of an open decision does to
//! the object it names ([`PickRole`]), read from the posing frame, its stage
//! and the frame a `Choose` frame delivers to, never from card text (the
//! policy view's pick role, 22 "The seat view an encoder reads").
//!
//! Design: [04-control-stack.md](../../../../../docs/hld/04-control-stack.md)
//! ("Decisions"), [22-encoders.md](../../../../../docs/hld/22-encoders.md).
//!
//! The frames say it as follows:
//!
//! - a `Choose` frame by its kind and destination: a pile ([`kind::PILE`],
//!   CR 700.3), a payment ([`kind::PAY`], an X to pay, CR 118.12, 107.3), a
//!   sacrifice ([`kind::PERMANENT`], 701.21), a discard (a [`kind::HAND`] pick
//!   for a `Resolve` or `Step` frame, 701.9, 514.1) or a mulligan's bottom (one
//!   for the `Game` frame, 103.5), whose order is then [`kind::LIBRARY`] picks; a card
//!   of an opening hand to act with is taken (103.6);
//! - a [`kind::LIBRARY`] pick for a `Resolve` frame by the suspended
//!   instruction: `SCRY` and `SURVEIL` (restarted at their own op, their state
//!   word in the frame's `aux`) split first, to the bottom (701.22a) or the
//!   graveyard (701.25a), then order an end; manifest dread keeps the pick
//!   (701.62a); a `SEARCH` just before the resume pc takes it (701.23a, and a
//!   look's take, 701.20e). Only this read needs the program; without one it is
//!   [`PickRole::None`];
//! - the legend rule's choice of an `Sba` frame keeps the pick (704.5j);
//! - a cast's or activation's mana window and cost picks pay (601.2g, 601.2h);
//! - a `TriggerOrder` frame's ordering places a trigger next (603.3b).
//!
//! Every other decision, and a `CHOOSE_OBJ` pick whose use the following
//! instructions decide, is [`PickRole::None`].
//!
//! Cost: a few frame-byte reads; one instruction decode for a library choice
//! inside a resolution. Nothing here runs unless an encoder asks.

use core::mem::offset_of;

use gx_prog::op::{Arg, CHOICE_NUMBER, Opcode};
use gx_state::event::emit::set_tail;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::d09_sba::SbaFrame;
use gx_view::derive::Program;
use gx_view::sba_cand::obj;

use super::{CKIND, DEST, KINDX, kind, option};
use crate::control::{FrameKind, FrameRef, activate, cast, frame_at, game, trigger};

/// What a pick does to the object (or the answer) it names. The values are
/// stable: an encoder writes them as a feature.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PickRole {
    /// No pick, or a pick whose use the frames do not say.
    #[default]
    None = 0,
    /// The pick is taken for the effect: a search's or a look's find
    /// (CR 701.23a, 701.20e).
    Take = 1,
    /// The pick stays; the others go (CR 704.5j, 701.62a).
    Keep = 2,
    /// The pick leaves its controller's use: a discard or a sacrifice
    /// (CR 701.9, 514.1, 701.21).
    Lose = 3,
    /// The pick goes to the bottom of its library (CR 701.22a, 103.5).
    Bottom = 4,
    /// The pick goes to its owner's graveyard (CR 701.25a).
    Graveyard = 5,
    /// The pick takes the next position of an order (CR 701.22a, 103.5,
    /// 603.3b).
    Order = 6,
    /// The picks are one pile (CR 700.3).
    Pile = 7,
    /// The pick pays a cost (CR 601.2g, 601.2h, 118.12, 107.3).
    Pay = 8,
}

/// The [`PickRole`] of the decision the frame at byte `at` poses; `prog`
/// decodes the suspended instruction of a library choice in a resolution.
pub fn role(
    prog: Option<&dyn Program>,
    frames: &[u8],
    used: u16,
    slots: &[Slot],
    at: u16,
) -> PickRole {
    let Some(f) = frame_at(frames, used, at) else {
        return PickRole::None;
    };
    let byte = |off: usize| frames.get(usize::from(f.at) + off).copied();
    match f.kind {
        FrameKind::Choose => choose_role(prog, frames, used, slots, f),
        FrameKind::Sba if byte(offset_of!(SbaFrame, choice)) == Some(obj::LEGEND as u8) => {
            PickRole::Keep
        }
        FrameKind::Cast if matches!(f.pc, cast::stage::MANA | cast::stage::COSTS) => PickRole::Pay,
        FrameKind::Activate if matches!(f.pc, activate::stage::MANA | activate::stage::COSTS) => {
            PickRole::Pay
        }
        FrameKind::TriggerOrder if f.pc < trigger::targets::MODE_PC => PickRole::Order,
        _ => PickRole::None,
    }
}

/// [`role`] of a `Choose` frame `f`.
fn choose_role(
    prog: Option<&dyn Program>,
    frames: &[u8],
    used: u16,
    slots: &[Slot],
    f: FrameRef,
) -> PickRole {
    let base = usize::from(f.at);
    let (Some(&ck), Some(&kx)) = (frames.get(base + CKIND), frames.get(base + KINDX)) else {
        return PickRole::None;
    };
    if kx == kind::PILE {
        return PickRole::Pile;
    }
    let dest = le(frames, base + DEST, 2).and_then(|d| frame_at(frames, used, d as u16));
    match (ck & 0x0f, dest.map(|d| d.kind)) {
        (kind::PAY, _) => PickRole::Pay,
        (kind::OPTION, _) if option::is_pay_x(frames, used, f.at) => PickRole::Pay,
        // CR 602.2b: which counters a cost takes.
        (kind::OPTION, Some(FrameKind::Activate))
            if option::is_counter_kind(frames, used, f.at) =>
        {
            PickRole::Pay
        }
        (kind::OBJECT, _) if super::several::paid_by(frames, used, f).is_some() => PickRole::Pay,
        (kind::PERMANENT, _) => PickRole::Lose,
        (kind::HAND, Some(FrameKind::Game)) => PickRole::Bottom,
        (kind::HAND, Some(FrameKind::Resolve | FrameKind::Step)) => PickRole::Lose,
        (kind::LIBRARY, Some(FrameKind::Game)) => {
            if dest.is_some_and(|d| d.pc == game::pc::OPENING) {
                PickRole::Take
            } else {
                PickRole::Order
            }
        }
        (kind::LIBRARY, Some(FrameKind::Resolve)) => prog
            .zip(dest)
            .and_then(|(p, d)| library_role(p, frames, slots, d))
            .unwrap_or_default(),
        _ => PickRole::None,
    }
}

/// [`role`] of a library choice for the suspended `Resolve` frame `d`.
fn library_role(
    prog: &dyn Program,
    frames: &[u8],
    slots: &[Slot],
    d: FrameRef,
) -> Option<PickRole> {
    let at = usize::from(d.at);
    let op_at = |pc: u16| crate::control::resolve::fused::instr_in(prog, slots, frames, at, pc);
    let aux = le(frames, at + offset_of!(FrameResolve, aux), 4).unwrap_or(0);
    // A restarting op keeps a non-zero state word; a finished one's is 0.
    match op_at(d.pc).map(|i| i.op) {
        Some(op @ (Opcode::Scry | Opcode::Surveil)) if aux != 0 => {
            Some(if crate::exec::ScryState::decode(aux).ordering() {
                PickRole::Order
            } else if op == Opcode::Scry {
                PickRole::Bottom
            } else {
                PickRole::Graveyard
            })
        }
        Some(Opcode::Manifest) if aux != 0 => Some(PickRole::Keep),
        _ => (op_at(d.pc.checked_sub(1)?)?.op == Opcode::Search).then_some(PickRole::Take),
    }
}

/// What a number is chosen for, where a routine asks for one of each of several objects (CR 608.2d).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NumberFor {
    /// The object the open question is about.
    pub object: ObjRef,
    /// How many of the objects picked before come after it; `None` where the loop is over a filter.
    pub later: Option<u16>,
}

/// Whether the number question of the frame at byte `at` is a secret one (CR 101.4): its answer goes to
/// `HIDE_ANSWER`, the op after it. Cost: a decode of two ops.
pub fn is_secret(prog: &dyn Program, frames: &[u8], used: u16, slots: &[Slot], at: u16) -> bool {
    let next = |back: u16| {
        let f = frame_at(frames, used, at).filter(|f| f.kind == FrameKind::Choose)?;
        let d = frame_at(
            frames,
            used,
            le(frames, usize::from(f.at) + DEST, 2)? as u16,
        )
        .filter(|d| d.kind == FrameKind::Resolve)?;
        let pc = d.pc.checked_sub(back)?;
        crate::control::resolve::fused::instr_in(prog, slots, frames, usize::from(d.at), pc)
    };
    next(0).is_some_and(|i| i.op == Opcode::HideAnswer)
        && next(1).is_some_and(|i| matches!(i.op, Opcode::ChooseValue | Opcode::ChooseSeat))
}

/// What the players choose secretly from as a stack object resolves (CR 101.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecretOf {
    /// A number from the first to the last.
    Numbers(u8, u8),
    /// A player, kept as the bit of the seat; `others` when nobody may choose themselves.
    Seats {
        /// Whether the one who chooses is no choice.
        others: bool,
    },
}

/// What the answers kept for the object `owner`, which resolves, were chosen from; `None` when it isn't resolving or
/// its text asks for none. It reads the text alone. Cost: a decode of the ops up to the first `HIDE_ANSWER`.
pub fn secret_of(
    prog: &dyn Program,
    (frames, used, top): (&[u8], u16, u16),
    slots: &[Slot],
    owner: u32,
) -> Option<SecretOf> {
    let of = |f: &FrameRef| {
        let at = usize::from(f.at) + offset_of!(FrameResolve, obj);
        f.kind == FrameKind::Resolve && le(frames, at, 4) == Some(owner)
    };
    let mut f = frame_at(frames, used, top);
    while let Some(x) = f.filter(|x| !of(x)) {
        f = frame_at(frames, used, x.below);
    }
    let at = usize::from(f?.at);
    let op = |pc: u16| crate::control::resolve::fused::instr_in(prog, slots, frames, at, pc);
    let hide = (0..).map_while(|pc| Some((pc, op(pc)?)));
    let (hide, _) = hide.into_iter().find(|(_, i)| i.op == Opcode::HideAnswer)?;
    let (asks, of_player) = crate::exec::asked_before(hide, op)?;
    if of_player {
        // `gx-compile::routine::pick_player::question`: the seat that is left out is taken off the mask first.
        let others =
            (hide.saturating_sub(6)..hide).any(|pc| op(pc).is_some_and(|i| i.op == Opcode::Sub));
        return Some(SecretOf::Seats { others });
    }
    match op(hide.checked_sub(2)?)?.args {
        [r, Arg::Imm(range), _] if r == asks.args[0] => {
            let [lo, hi] = range.to_le_bytes();
            Some(SecretOf::Numbers(lo, hi))
        }
        _ => None,
    }
}

/// The object the number question of the frame at byte `at` is about: the one that the loop around the
/// suspended `CHOOSE_VALUE` of a `Resolve` frame is at. `None` for any other decision, and for a number asked
/// once. Cost: a decode for each op from the loop's head to the question.
pub fn number_for(
    prog: &dyn Program,
    frames: &[u8],
    used: u16,
    slots: &[Slot],
    at: u16,
) -> Option<NumberFor> {
    let f = frame_at(frames, used, at).filter(|f| f.kind == FrameKind::Choose)?;
    let base = usize::from(f.at);
    (frames.get(base + CKIND)? & 0x0f == kind::OPTION).then_some(())?;
    let d = frame_at(frames, used, le(frames, base + DEST, 2)? as u16)
        .filter(|d| d.kind == FrameKind::Resolve)?;
    let at = usize::from(d.at);
    let op_at = |pc: u16| crate::control::resolve::fused::instr_in(prog, slots, frames, at, pc);
    let posed = op_at(d.pc.checked_sub(1)?)?;
    (posed.op == Opcode::ChooseValue && posed.args[1] == Arg::Imm(CHOICE_NUMBER)).then_some(())?;
    // The nearest loop whose end lies past the question.
    let head = (0..d.pc).rev().find_map(|pc| {
        let i = op_at(pc)?;
        let Arg::Imm(end) = i.args[2] else {
            return None;
        };
        (matches!(i.op, Opcode::ForEachIn | Opcode::ForEachObj) && end >= d.pc).then_some(i)
    })?;
    let Arg::Reg(reg) = head.args[0] else {
        return None;
    };
    let regs = at + offset_of!(FrameResolve, regs);
    let object = ObjRef::from_u32(le(frames, regs + 4 * usize::from(reg), 4)?);
    let slot = usize::from(gx_state::store::resolve(slots, object)?);
    let later = match head.args[1] {
        Arg::Imm(set) if head.op == Opcode::ForEachIn => {
            let len = slots.len() / 8;
            let from = at + FrameResolve::SIZE + set_tail::SETS + usize::from(set) * len;
            let set = frames.get(from..from + len)?;
            let after = (slot + 1..slots.len())
                .filter(|i| set.get(i / 8).is_some_and(|b| b >> (i % 8) & 1 != 0));
            Some(after.count() as u16)
        }
        _ => None,
    };
    Some(NumberFor { object, later })
}

/// The little-endian word of `w` bytes at `at` of `frames`.
fn le(frames: &[u8], at: usize, w: usize) -> Option<u32> {
    let b = frames.get(at..at + w)?;
    Some(b.iter().rev().fold(0, |v, &x| v << 8 | u32::from(x)))
}
