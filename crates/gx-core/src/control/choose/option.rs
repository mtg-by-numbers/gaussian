//! `gx-core::control::choose::option`: the labelled option `Choose` kind
//! ([`super::kind::OPTION`]): one of `n` instruction lists a resolving
//! ability offers its controller (CR 608.2d, 700.2).
//!
//! Design: [04-control-stack.md](../../../../../docs/hld/04-control-stack.md).
//!
//! `CHOOSE_VALUE dst, #(OPTION_BASE + n), seat` (`exec::choice::option`)
//! suspends the `Resolve` frame and pushes a frame of this kind above it. The
//! option count `n` is kept in the frame's `filter` field. The legal list is
//! `CHOOSE | 0` to `CHOOSE | n - 1` with no `DONE` (`min = max = 1`), so a
//! reader sees `n` options numbered in the order the card's text lists them,
//! never a yes or no. The decision's `count` is `n`.
//!
//! [`answer`] keeps the chosen index in the frame's pick set;
//! [`deliver_picks`] writes it into register `reg` of the destination
//! `Resolve` frame through `resolve::put_reg`. A seat that left before
//! answering delivers nothing and the register stays 0 (CR 800.4a), the first
//! option's index.
//!
//! Cost: cold; runs only when a routine poses an option choice.

use gx_state::event::{EmitStore, Event};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::View;

use super::{DEST, FILTER, PICKED, Pick, REG, SEAT, SET, byte, has};
use crate::control::{Ctx, FrameKind, FrameRef, GameStore, StepError};
use crate::legal::{Sink, arg_of, class, class_of, code};

/// An option index is an answer, not an object: `DONE` is never legal.
pub(super) const ANSWERS: bool = true;

/// Whether slot `i` is a candidate for `seat`: never (an option names no
/// object).
pub(super) fn candidate<G: EmitStore>(g: &mut G, v: &View<'_>, seat: u8, i: usize) -> bool {
    let _ = (g, v, seat, i);
    false
}

/// The row an object pick becomes: none (an option is delivered into a
/// register by [`deliver_picks`]).
pub(super) fn pick_row(dest: FrameKind, seat: u8, o: ObjRef) -> Result<Event, StepError> {
    let _ = (seat, o);
    Err(StepError::Unbuilt(dest))
}

/// A yes or no answer: none (an option is delivered by [`deliver_picks`]).
pub(super) fn deliver<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dest: u16,
    seat: u8,
    reg: u8,
    pick: Pick,
) -> Result<(), StepError> {
    let _ = (seat, reg, pick);
    let d = cx.frame(dest).ok_or(StepError::BadFrame(dest))?;
    Err(StepError::Unbuilt(d.kind))
}

/// The option count of the `OPTION` frame at `at`.
fn count<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> u32 {
    cx.read(at + FILTER, 2) as u32
}

/// Records `n` options in the `OPTION` frame at `at` (`filter` holds the count).
pub(crate) fn set_count<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    n: u8,
) -> Result<(), StepError> {
    cx.set(usize::from(at) + FILTER, 2, u64::from(n))
}

/// The legal list: `CHOOSE | 0..n`, ascending, with no `DONE`.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) {
    let n = count(cx, usize::from(f.at));
    sink.push_range(code(class::CHOOSE, 0), n);
}

/// Answers frame `f` with `action`: `CHOOSE | i` for `i < n` records `i` and
/// counts the pick; anything else (including `DONE`) is out of range.
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    let at = usize::from(f.at);
    if class_of(action) != class::CHOOSE || arg_of(action) >= count(cx, at) {
        return Err(StepError::OutOfRange);
    }
    cx.set(at + SET, 4, u64::from(arg_of(action)))?;
    cx.set(at + PICKED, 1, 1)
}

/// Delivers the chosen index into register `reg` of the destination
/// `Resolve` frame, or into the mana ability's `Activate` frame; any other
/// destination is `Unbuilt`. A seat that left
/// before answering delivers nothing (CR 800.4a).
pub(super) fn deliver_picks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    let at = usize::from(f.at);
    let dest = cx.read(at + DEST, 2) as u16;
    let seat = byte(cx.g, at + SEAT);
    let reg = byte(cx.g, at + REG);
    let kind = cx.frame(dest).ok_or(StepError::BadFrame(dest))?.kind;
    if !matches!(kind, FrameKind::Resolve | FrameKind::Activate) {
        return Err(StepError::Unbuilt(kind));
    }
    if !has(cx.live_mask(), seat) || byte(cx.g, at + PICKED) == 0 {
        return Ok(());
    }
    let idx = cx.read(at + SET, 4) as u32;
    if kind == FrameKind::Activate {
        return crate::control::activate::answered(cx, dest, idx);
    }
    crate::control::resolve::put_reg(cx, dest, reg, idx)
}
