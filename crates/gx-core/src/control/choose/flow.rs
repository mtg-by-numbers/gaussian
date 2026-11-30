//! `gx-core::control::choose::flow`: the flow family's `Choose` kind
//! ([`super::kind::FLOW`]): a "you may" asked inside a resolution (CR 608.2d).
//!
//! `CHOOSE_MAY` (`exec::choice`) suspends the `Resolve` frame and pushes a
//! frame of this kind above it: one yes-or-no answer ([`ANSWERS`]) from the
//! ability's controller, posed as `CHOOSE | 0` (no) and `CHOOSE | 1` (yes).
//! [`deliver`] writes 1 or 0 into the destination register of the
//! `Resolve` frame, which then runs on. A seat that left before answering
//! is never delivered to (`choose::deliver_all`), so the register keeps
//! the 0 the op left there: "no" (CR 800.4a). No slot is a candidate and
//! no object is picked.
//!
//! Cost: one frame push and one decision per "you may" that runs; nothing
//! for a routine without one.

use gx_state::event::{EmitStore, Event};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::View;

use super::Pick;
use crate::control::{Ctx, FrameKind, GameStore, StepError};

/// The kind's picks are answers (yes or no, as `kind::YES_NO`), not objects.
pub(super) const ANSWERS: bool = true;

/// Whether slot `i` is a candidate for `seat`: none (the picks are answers).
pub(super) fn candidate<G: EmitStore>(g: &mut G, v: &View<'_>, seat: u8, i: usize) -> bool {
    let _ = (g, v, seat, i);
    false
}

/// The row an object pick of `seat` becomes at a destination of kind
/// `dest`: none (the picks are answers).
pub(super) fn pick_row(dest: FrameKind, seat: u8, o: ObjRef) -> Result<Event, StepError> {
    let _ = (seat, o);
    Err(StepError::Unbuilt(dest))
}

/// Hands `seat`'s answer to the destination frame at `dest`: into register
/// `reg` of a `Resolve` frame, 1 for yes and 0 for no (CR 608.2d); any
/// other destination is `Unbuilt`.
pub(super) fn deliver<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dest: u16,
    seat: u8,
    reg: u8,
    pick: Pick,
) -> Result<(), StepError> {
    let _ = seat;
    let d = cx.frame(dest).ok_or(StepError::BadFrame(dest))?;
    match (d.kind, pick) {
        (FrameKind::Resolve, Pick::YesNo(yes)) => {
            crate::control::resolve::put_reg(cx, dest, reg, u32::from(yes))
        }
        (k, _) => Err(StepError::Unbuilt(k)),
    }
}
