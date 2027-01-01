//! `gx-core::control::choose::damage`: the combat damage `Choose` kind
//! ([`super::kind::DAMAGE`]): the amount of a blocked attacker's damage one
//! recipient takes (CR 510.1c, 702.19b).
//!
//! Design: [10-combat.md](../../../../../docs/hld/10-combat.md) "Damage
//! assignment". The bounds, the default and where the amounts wait are
//! `combat::assign`'s; this file is its kind's row in the table of
//! `choose.rs` (`family!`). An amount is one answer, not an object pick
//! ([`ANSWERS`]: the seat always has one left, and `DONE` is never legal),
//! so its list (`CHOOSE | n`, `lo` to `hi`), its answer (kept in the pick
//! set) and its delivery (once, to the `CombatDamage` frame) are the three
//! amount handlers below, which `choose.rs` calls for this kind in place of
//! its yes-or-no paths. No slot is a candidate and no object pick is built.

use gx_state::event::{EmitStore, Event};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::View;

use super::Pick;
use crate::control::combat::assign;
use crate::control::{Ctx, FrameKind, FrameRef, GameStore, StepError};
use crate::legal::Sink;

/// An amount is an answer, not an object: the seat always has one to give.
pub(super) const ANSWERS: bool = true;

/// Whether slot `i` is a candidate for `seat`: never (an amount names no
/// object).
pub(super) fn candidate<G: EmitStore>(g: &mut G, v: &View<'_>, seat: u8, i: usize) -> bool {
    let _ = (g, v, seat, i);
    false
}

/// The row an object pick becomes: none (no object is picked).
pub(super) fn pick_row(dest: FrameKind, seat: u8, o: ObjRef) -> Result<Event, StepError> {
    let _ = (seat, o);
    Err(StepError::Unbuilt(dest))
}

/// A yes or no answer: none (an amount is delivered by [`deliver_amount`]).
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

/// The legal list of frame `f`: `CHOOSE | n` from the bound `lo` to `hi`.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) {
    assign::list(cx, f, sink);
}

/// Whether there is an amount to choose still: the creatures it is divided among may have left the
/// game with their controller (CR 800.4a).
pub(super) fn any_left<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    assign::asks(cx, f)
}

/// Answers frame `f` with `action`: an amount within the bounds, kept in
/// the pick set; anything else is out of range.
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    assign::answer(cx, f, action)
}

/// Hands frame `f`'s amount (the default when the seat could not answer)
/// to its `CombatDamage` frame.
pub(super) fn deliver_amount<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    assign::deliver(cx, f)
}
