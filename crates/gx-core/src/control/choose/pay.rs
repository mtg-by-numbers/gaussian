//! `gx-core::control::choose::pay`: the pay family's `Choose` kind
//! ([`super::kind::PAY`]): the yes or no a payment an instruction makes asks
//! of its payer (CR 118.12, 608.2c).
//!
//! `PAY_COST`'s ask (`exec::pay`) suspends the `Resolve` frame and pushes a
//! frame of this kind above it: one yes-or-no answer ([`ANSWERS`]) from the
//! payer, posed as `CHOOSE | 0` (no) and `CHOOSE | 1` (yes). [`deliver`]
//! writes 1 or 0 into the payment's register of the `Resolve` frame; the
//! pay op after it makes the payment. A seat that left before answering is
//! never delivered to (`choose::deliver_all`), so the register keeps the 0
//! the ask left there: "no" (CR 800.4a). No slot is a candidate.
//!
//! Cost: one decision per payment the payer can make; nothing otherwise.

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

/// Whether the frame at `at` (of `frames`, `used` bytes in use) is a `PAY`
/// ask that carries [`super::UNLESS`]: the election of "unless you pay" (CR
/// 118.12, 702.21a), not an ordinary "you may pay".
pub fn is_unless(frames: &[u8], used: u16, at: u16) -> bool {
    use gx_state::store::d04_control_stack::FrameChoose;
    let Some(f) = crate::control::frame_at(frames, used, at) else {
        return false;
    };
    let ck = frames.get(usize::from(f.at) + core::mem::offset_of!(FrameChoose, ckind));
    f.kind == FrameKind::Choose
        && ck.is_some_and(|&c| c & 0x0f == super::kind::PAY && c & super::UNLESS != 0)
}

/// Hands `seat`'s answer to the destination frame at `dest`: into register
/// `reg` of a `Resolve` frame, 1 for yes and 0 for no (CR 118.12); any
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
