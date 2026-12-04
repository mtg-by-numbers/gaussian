//! Paying life as a cost (CR 119.4, 119.8, 118.12), split out of
//! `costs.rs`.

use gx_state::event::Event;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::super::{Ctx, Flow, FrameRef, GameStore, StepError};
use super::{PART, Paid, emit};

/// Pays `n` life (CR 119.4): a `LoseLife` row, or nothing for 0, which is
/// payable at any life total even a negative one (CR 119.4b). A payment whose
/// loss a `class::CANT` replacement drops is no payment (CR 119.8, 118.12):
/// the leg fails, so the activation rolls back rather than marking it paid.
pub(super) fn pay_life<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    src: ObjRef,
    seat: u8,
    n: u16,
    nx: u8,
) -> Result<Paid, StepError> {
    let at = f.at as usize;
    // Paying 0 is always possible; `can_pay_life` says so (CR 119.4b).
    if !super::super::super::pay::can_pay_life(cx, seat, i32::from(n)) {
        return Ok(Paid::Fail);
    }
    cx.set(at + PART, 1, u64::from(nx))?;
    if n > 0 {
        // A replacement that drops the whole row (or skips it) lost no life, so
        // the leg it pays did not happen either (CR 119.8, 614.17c).
        let ev = Event::lose_life(0, seat, u32::from(n), src.to_u32());
        if !emit(cx, f, &ev)? {
            return Ok(Paid::Fail);
        }
    }
    Ok(Paid::On(Flow::Continue))
}
