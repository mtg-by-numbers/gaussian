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
    // Engine point (CR 118.3b): wrong, the life is never subtracted. Engine
    // point (CR 119.4b): wrong, a payment of 0 life is a loss of 0.
    if (n > 0 || gx_state::mutant::on("zero-life-payment-is-a-loss"))
        && !gx_state::mutant::on("life-payment-skipped")
    {
        // A replacement that drops the whole row (or skips it) lost no life, so
        // the leg it pays did not happen either (CR 119.8, 614.17c).
        let ev = Event::lose_life(0, seat, u32::from(n), src.to_u32());
        if !emit(cx, f, &ev)? {
            return Ok(Paid::Fail);
        }
    }
    Ok(Paid::On(Flow::Continue))
}

/// The units a [`spell_legs::LIFE_VALUE`] leg pays in the cost-only frame `f`:
/// the amount its payment read (`exec::pay::SCALE_AT`, CR 118.12, 608.2c). A
/// frame with no written amount pays none.
fn units<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> u32 {
    use crate::exec::pay::{SCALE_AT, SCALE_ON};
    let cost_only =
        cx.read(f.at as usize + super::super::FLAGS, 1) as u8 & super::super::flag::COST_ONLY != 0;
    let s = cx.read(f.at as usize + SCALE_AT, 2) as u16;
    if !cost_only || s & SCALE_ON == 0 {
        return 0;
    }
    // Engine point (CR 118.12, 119.4): wrong, the amount read is ignored and
    // one life is paid.
    if gx_state::mutant::on("life-value-pays-one") {
        return 1;
    }
    u32::from(s & !SCALE_ON)
}

/// Pays `n` life for each unit of the amount the frame holds (CR 119.4,
/// 118.12): the whole amount as one `LoseLife` row. An amount past what a
/// leg holds is no payment.
pub(super) fn pay_value<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    src: ObjRef,
    seat: u8,
    n: u16,
    nx: u8,
) -> Result<Paid, StepError> {
    let total = u32::from(n).saturating_mul(units(cx, f));
    match u16::try_from(total) {
        Ok(t) => pay_life(cx, f, src, seat, t, nx),
        Err(_) => Ok(Paid::Fail),
    }
}

/// Whether `seat` can pay the `LIFE_VALUE` legs of `costs` for `units` units
/// (CR 119.4: not more than its life; CR 119.8): the test a payment asks
/// before it offers the choice.
pub(crate) fn value_payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    costs: &[gx_prog::spell::Leg],
    units: u32,
) -> bool {
    let total: u32 = costs
        .iter()
        .filter(|l| l.kind == gx_prog::spell_legs::LIFE_VALUE)
        .map(|l| u32::from(l.n).saturating_mul(units))
        .sum();
    total == 0
        || (total <= u32::from(u16::MAX)
            && super::super::super::pay::can_pay_life(cx, seat, total as i32))
}
