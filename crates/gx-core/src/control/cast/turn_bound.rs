//! The cast restriction "only from the caster's `n`-th turn on" (CR 601.3,
//! 117.1a): the turn bound a face's casting records name, read by
//! `castable_card` in the parent module.

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::chars;

use super::super::{Ctx, GameStore, StepError};

/// The first turn this face may be cast from: the largest turn bound among its
/// casting records, `None` when none names one. Cold: only a program with a
/// casting record reaches it, and a program without one never pays for it.
#[cold]
#[inline(never)]
pub(super) fn after_turn(prog: &dyn gx_view::derive::Program, card: u16, face: u8) -> Option<u8> {
    chars::casting_active(prog, card, face)
        .map(|c| c.after_turn())
        .filter(|&n| n != 0)
        .max()
}

/// Whether `seat` may cast the card in `slot` now, by the face's turn bound
/// (CR 601.3, 117.1a): true for a face with no bound, else only once the
/// seat's own turns begun reach it.
pub(super) fn allows<J, L, G, C>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    card: u16,
    face: u8,
) -> Result<bool, StepError>
where
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
{
    let Some(n) = after_turn(cx.env.derive.prog, card, face) else {
        return Ok(true);
    };
    Ok(cx
        .g
        .regions()
        .seat_facts
        .get(usize::from(seat))
        .is_some_and(|f| f.turns_taken >= u16::from(n)))
}
