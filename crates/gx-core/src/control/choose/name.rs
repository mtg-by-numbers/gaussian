//! `gx-core::control::choose::name`: the card-name `Choose` kind
//! ([`super::kind::NAME`]): choosing a card name for `CHOOSE_VALUE` (CR 201.4
//! bounded approximation, CR 101.3, CR 608.2d, CR 800.4a).
//!
//! Design: [04-control-stack.md](../../../../../docs/hld/04-control-stack.md).
//!
//! `CHOOSE_VALUE` (`exec::choice::name`) suspends the `Resolve` frame and
//! pushes a frame of this kind above it. The legal list is one
//! `CHOOSE | idx` per entry of `Program::choosable_names()` in ascending index
//! order, with no `DONE` (`min = max = 1`); candidates need no bitset because
//! the list is read straight from the program slice. With zero choosable names
//! the choice is skipped and the destination register stays 0 (CR 101.3).
//!
//! [`answer`] keeps the chosen index in the frame's pick set; [`deliver_picks`]
//! delivers `choosable_names()[idx]` as a plain `u32` name id into register
//! `reg` of the destination `Resolve` frame through `resolve::put_reg` (the
//! same path `choose::flow` uses). A seat that left before answering delivers
//! nothing and the register stays 0 (CR 800.4a).
//!
//! Cost: cold; runs only when a routine poses `CHOOSE_VALUE`.

use gx_state::event::{EmitStore, Event};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::View;

use super::{DEST, PICKED, Pick, REG, SEAT, SET, byte, has};
use crate::control::{Ctx, FrameKind, FrameRef, GameStore, StepError};
use crate::legal::{Sink, arg_of, class, class_of, code};

/// A card name is an answer, not an object: `DONE` is never legal.
pub(super) const ANSWERS: bool = true;

/// Whether slot `i` is a candidate for `seat`: never (a card name names no
/// object).
pub(super) fn candidate<G: EmitStore>(g: &mut G, v: &View<'_>, seat: u8, i: usize) -> bool {
    let _ = (g, v, seat, i);
    false
}

/// The row an object pick becomes: none (a card name is delivered into a
/// register by [`deliver_picks`]).
pub(super) fn pick_row(dest: FrameKind, seat: u8, o: ObjRef) -> Result<Event, StepError> {
    let _ = (seat, o);
    Err(StepError::Unbuilt(dest))
}

/// A yes or no answer: none (a card name is delivered by [`deliver_picks`]).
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

/// The legal list of a `NAME` frame: `CHOOSE | idx` for each entry of
/// `Program::choosable_names()` in ascending index order, with no `DONE`.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    sink: &mut Sink,
) {
    let len = cx.env.derive.prog.choosable_names().len();
    for idx in 0..len {
        if !sink.push(code(class::CHOOSE, idx as u32)) {
            return;
        }
    }
}

/// Answers frame `f` with `action`: `CHOOSE | idx` for an index in
/// `Program::choosable_names()` records `idx` in the pick set and counts the
/// pick; anything else (including `DONE`) is out of range.
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    let idx = arg_of(action);
    let len = cx.env.derive.prog.choosable_names().len();
    if class_of(action) != class::CHOOSE || (idx as usize) >= len {
        return Err(StepError::OutOfRange);
    }
    let at = usize::from(f.at);
    cx.set(at + SET, 4, u64::from(idx))?;
    cx.set(at + PICKED, 1, 1)
}

/// Delivers `choosable_names()[idx]` into register `reg` of the destination
/// `Resolve` frame through `resolve::put_reg`. A seat that left before
/// answering (CR 800.4a) or an empty name list (CR 101.3) delivers nothing and
/// the register stays 0. Any other destination is `Unbuilt`.
pub(super) fn deliver_picks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    let at = usize::from(f.at);
    let dest = cx.read(at + DEST, 2) as u16;
    let seat = byte(cx.g, at + SEAT);
    let reg = byte(cx.g, at + REG);
    let kind = cx.frame(dest).ok_or(StepError::BadFrame(dest))?.kind;
    if kind != FrameKind::Resolve {
        return Err(StepError::Unbuilt(kind));
    }
    if !has(cx.live_mask(), seat) || byte(cx.g, at + PICKED) == 0 {
        return Ok(());
    }
    let idx = cx.read(at + SET, 4) as usize;
    let Some(&name_id) = cx.env.derive.prog.choosable_names().get(idx) else {
        return Ok(());
    };
    crate::control::resolve::put_reg(cx, dest, reg, name_id)
}
