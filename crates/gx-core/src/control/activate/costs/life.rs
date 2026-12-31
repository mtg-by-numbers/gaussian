//! Paying life as a cost (CR 119.4, 119.8, 118.12), split out of
//! `costs.rs`.

use gx_prog::spell::{Ability, Leg, leg};
use gx_prog::spell_legs;
use gx_state::event::Event;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::super::{Ctx, Flow, FrameRef, GameStore, StepError};
use super::{PART, Paid, SEAT, emit};

/// Pays `n` life for a cost in frame `f`, of a spell or of an ability (CR 118.3b, 119.4): the loss is proposed
/// through `act`, so that replacement effects change it and triggers see it. `src` is the spell, or the source
/// of the ability. False where it cannot be paid: too little life, or an effect that says that none is lost
/// (CR 119.8, 118.12); the caller takes the play back.
///
/// The caller moves its frame on first: where a replacement asks something (CR 616.1), the payment is made as
/// that `Replace` frame ends, and the caller's own goes on from there.
pub(in crate::control) fn pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (seat, n): (u8, u16),
    src: ObjRef,
) -> Result<bool, StepError> {
    // Paying 0 is always possible, at any life total (CR 119.4b).
    if !super::super::super::pay::can_pay_life(cx, seat, i32::from(n)) {
        return Ok(false);
    }
    // Engine point (CR 119.4b): wrong, a payment of 0 life is a loss of 0. Engine point (CR 118.3b):
    // wrong, the life is never subtracted.
    let none = n == 0 && !gx_state::mutant::on("zero-life-payment-is-a-loss");
    if none || gx_state::mutant::on("life-payment-skipped") {
        return Ok(true);
    }
    emit(
        cx,
        f,
        &Event::lose_life(0, seat, u32::from(n), src.to_u32()),
    )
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

/// The life part `l` takes from `seat` as a listing knows it: 0 for one whose amount the payment itself
/// reads (`value_payable` asks), `None` for one that is undefined (CR 903.4f).
pub(super) fn listed<G: GameStore>(g: &mut G, seat: u8, l: &Leg) -> Option<u32> {
    match l.kind {
        leg::LIFE => Some(u32::from(l.n)),
        // CR 107.3a: any X may be 0.
        spell_legs::LIFE_VALUE | spell_legs::LIFE_X => Some(0),
        k => super::identity_life::of(g, seat, k),
    }
}

/// Pays the life part `l` of `ab`, at place `i`, in the activation `f` of `src`, and goes on to part `nx`.
pub(super) fn part<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (ab, l): (&Ability<'_>, &Leg),
    i: usize,
    (src, nx): (ObjRef, u8),
) -> Result<Paid, StepError> {
    let at = usize::from(f.at);
    let seat = cx.read(at + SEAT, 1) as u8;
    let Some(n) = owed(cx, f, (ab, l), i) else {
        return Ok(Paid::Fail);
    };
    cx.set(at + PART, 1, u64::from(nx))?;
    let paid = pay(cx, f, (seat, n), src)?;
    Ok(if paid {
        Paid::On(Flow::Continue)
    } else {
        Paid::Fail
    })
}

/// The life that part `l` of `ab`, at place `i`, takes in the activation `f`; `None` where it cannot
/// be paid (CR 119.4, 903.4f), as an amount past what a part holds.
fn owed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (ab, l): (&Ability<'_>, &Leg),
    i: usize,
) -> Option<u16> {
    match l.kind {
        leg::LIFE => Some(l.n),
        // CR 118.12, 608.2c: `n` life for each unit of the amount the frame holds.
        spell_legs::LIFE_VALUE => u16::try_from(u32::from(l.n).saturating_mul(units(cx, f))).ok(),
        // CR 107.4f, 119.4: a symbol announced as 2 life is paid here (the source's at its leg).
        leg::FLEX_PIP | spell_legs::MANA_COST_OF_SOURCE => {
            Some(super::super::flex::life_at(cx, f, ab, i))
        }
        k => {
            let seat = cx.read(usize::from(f.at) + SEAT, 1) as u8;
            let n = super::identity_life::of(cx.g, seat, k)?;
            Some(u16::try_from(n).unwrap_or(u16::MAX))
        }
    }
}

/// Whether `seat` can pay the `LIFE_VALUE` legs of `costs` for `units` units
/// (CR 119.4: not more than its life; CR 119.8): the test a payment asks
/// before it offers the choice.
pub(crate) fn value_payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    costs: &[Leg],
    units: u32,
) -> bool {
    let total: u32 = costs
        .iter()
        .filter(|l| l.kind == spell_legs::LIFE_VALUE)
        .map(|l| u32::from(l.n).saturating_mul(units))
        .sum();
    total == 0
        || (total <= u32::from(u16::MAX)
            && super::super::super::pay::can_pay_life(cx, seat, total as i32))
}
