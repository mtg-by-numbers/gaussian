//! `gx-core::control::step::draws`: how many cards the active player has drawn in the draw step
//! that runs (CR 504.1), for "except the first one they draw in each of their draw steps".
//!
//! The draw step's `Step` frame holds how many cards the active player had drawn this turn as the
//! step began: the 16-bit tally, low byte in `repeat`, high byte in `sba`. Both bytes are the
//! cleanup step's otherwise, and nothing else reads them in a draw step: `repeat` is read as a
//! cleanup ends, and `sba` only under [`super::flag::SBA_PUSHED`], which a cleanup alone sets. The
//! frame is made anew with zero bytes for each step, so an added draw step counts for itself.

use super::super::{Ctx, FrameKind, GameStore, StepError};
use super::{REPEAT, SBA, STEP, active, id};
use gx_state::event::emit::frame;
use gx_state::event::{EmitStore, tally};
use gx_state::journal::Journal;

/// The cards `seat` has drawn this turn.
pub(crate) fn drawn<G: EmitStore + ?Sized>(g: &mut G, seat: usize) -> u16 {
    let r = g.regions();
    let row = r.history.get(seat);
    row.and_then(|h| h.get(tally::DRAWS)).copied().unwrap_or(0)
}

/// Writes how many cards the active seat `a` had drawn as its draw step began, into the `Step`
/// frame at `at`.
pub(super) fn note<J: Journal, L: super::FullLog + ?Sized, G: GameStore, C: super::ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    a: usize,
) -> Result<(), StepError> {
    let n = drawn(cx.g, a);
    // Engine point (CR 504.1, wrong): a card drawn before the step is the first one drawn in it.
    if n == 0 || gx_state::mutant::on("draw-before-the-step-is-its-first") {
        return Ok(());
    }
    let [low, high] = n.to_le_bytes();
    cx.set(at + REPEAT, 1, u64::from(low))?;
    cx.set(at + SBA, 1, u64::from(high))
}

/// The cards `seat` has drawn in the draw step that runs, `None` when that is not `seat`'s own
/// draw step (CR 102.1, 504.1).
pub(crate) fn in_own_step<G: EmitStore + ?Sized>(g: &mut G, seat: u8) -> Option<u16> {
    if active(g) != seat {
        return None;
    }
    let before = noted(g)?;
    Some(drawn(g, usize::from(seat)).saturating_sub(before))
}

/// What [`note`] wrote into the `Step` frame that runs, `None` when it is no draw step's.
fn noted<G: EmitStore + ?Sized>(g: &mut G) -> Option<u16> {
    let r = g.regions();
    let mut at = usize::from(r.control.top);
    for _ in 0..r.control.depth {
        let f = r.frames.get(at..)?;
        if *f.first()? == FrameKind::Step as u8 {
            let draw = *f.get(STEP)? == id::DRAW;
            return draw.then_some(u16::from_le_bytes([*f.get(REPEAT)?, *f.get(SBA)?]));
        }
        let below = u16::from_le_bytes([*f.get(frame::BELOW)?, *f.get(frame::BELOW + 1)?]);
        if below == frame::NONE_BELOW {
            return None;
        }
        at = usize::from(below);
    }
    None
}
