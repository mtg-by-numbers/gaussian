//! `gx-core::control::cast::costs::rest`: whether the parts of a cast's cost past its mana can still be
//! paid once the mana is made (CR 118.3, 601.2h).
//!
//! A mana ability activated for the payment (CR 601.2g) can take the life or the permanent that
//! another part of the cost needs. The cast is taken back then (CR 734.1), so the caster is not
//! asked first which mana is spent.
//!
//! Cost: read only where a pick of mana would be asked.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Payment order (601.2h)".

use gx_prog::spell::leg;
use gx_prog::spell_legs;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::super::{Ctx, FrameRef, GameStore, StepError};
use super::super::blight_leg;

/// Whether `seat` can still pay what the cast of `o` in frame `f` costs past its mana: all the life
/// together (CR 119.4), and the objects its own cost part takes, counted as [`super::run`] does.
pub(in crate::control::cast) fn rest_payable<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    seat: u8,
) -> Result<bool, StepError> {
    // Engine point (wrong): the caster is asked for a cost that can no longer be paid.
    if gx_state::mutant::on("lost-cast-asks-which-mana") {
        return Ok(true);
    }
    let life = i32::try_from(super::life_left(cx, f)).unwrap_or(i32::MAX);
    if !crate::control::pay::can_pay_life(cx, seat, life) {
        return Ok(false);
    }
    if !cx.env.has_casting {
        return Ok(true);
    }
    cx.costing(f, |cx| match super::cost_leg(cx, f, o) {
        Some(l) if !matches!(l.kind, leg::LIFE | spell_legs::REVEAL_HAND) => {
            Ok(super::count(cx, o, seat, &l)? >= blight_leg::owed(&l))
        }
        _ => Ok(true),
    })
}
