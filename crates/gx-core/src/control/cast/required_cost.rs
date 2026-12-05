//! `gx-core::control::cast::required_cost`: a required additional cost with a
//! discard or a sacrifice (CR 601.2b, 601.2h, 118.8, 118.3).
//!
//! The face's `ADDITIONAL` casting record holds the part as its `alt` leg
//! ([`gx_prog::spell::leg::DISCARD`] or `SACRIFICE`) beside the mana part in
//! `pips`, which `Spell.additional` already adds to the total. Stage `COSTS`
//! pays the leg (`cast::costs`: one `Choose` per card or permanent, answered
//! by its move at once); [`refuses`] keeps a spell whose caster cannot pay it
//! out of the listing (CR 601.2b: a cost that cannot be paid cannot be
//! chosen), the spell itself never counting as a card to discard. The answer
//! is not memoised in the listing: a copy's own hand differs.
//!
//! Cost: a program with no casting record never reaches this module; a face
//! with none pays one record scan.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::casting::flag;
use gx_prog::spell::Leg;
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::Program;

use super::super::{Ctx, GameStore, StepError};
use super::costs;

/// The leg of the required additional cost of face `face` of `card`, if any.
fn of_face(prog: &dyn Program, card: u16, face: u8) -> Option<Leg> {
    prog.casting(card, face)
        .iter()
        .find(|c| c.flags & flag::ADDITIONAL != 0 && c.alt.kind != 0)
        .map(|c| c.alt)
}

/// The leg of the required additional cost of the spell in `slot` (CR 601.2h),
/// which stage `COSTS` pays.
pub(super) fn of_slot<G: EmitStore>(g: &mut G, prog: &dyn Program, slot: u16) -> Option<Leg> {
    let (card, face) = g
        .regions()
        .slots
        .get(usize::from(slot))
        .map(|s| (s.card, s.face))?;
    of_face(prog, card, face)
}

/// Whether the card in `slot`, listed for `seat`, has a required additional cost
/// the seat cannot pay: fewer cards in its hand (the spell excepted) or
/// permanents it controls than the leg asks (CR 601.2b, 118.3).
pub(super) fn refuses<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    (card, face): (u16, u8),
) -> Result<bool, StepError> {
    let Some(l) = of_face(cx.env.derive.prog, card, face) else {
        return Ok(false);
    };
    if gx_state::mutant::on("additional-cost-unchecked") {
        return Ok(false);
    }
    let inc =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .map_or(0, |s| s.incarnation);
    let o = ObjRef {
        slot,
        incarnation: inc,
    };
    Ok(costs::count(cx, o, seat, &l)? < l.n)
}

/// The card or permanent the caster picked for the leg, or under the
/// `additional-cost-wrong-card` engine point the first candidate instead
/// (CR 601.2h: the caster chooses what pays the cost).
pub(super) fn first_instead<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
    l: &Leg,
    picked: (u16, ObjRef),
) -> Result<(u16, ObjRef), StepError> {
    if !gx_state::mutant::on("additional-cost-wrong-card") {
        return Ok(picked);
    }
    let mut first = picked;
    let mut found = false;
    costs::each(cx, o, seat, l, |c| {
        if !found {
            first = (c.slot, c);
            found = true;
        }
        !found
    })?;
    Ok(first)
}
