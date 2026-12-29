//! `gx-core::control::activate::question_listed`: an activation that is not begun yet, its total
//! and its own cost read into a question for the payment judge (CR 602.2b, 118.3).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_prog::spell::{Ability, Leg, leg};
use gx_prog::spell_legs;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::cast::{convoke::TapPay, question::help};
use super::super::question::{Asked, Skip};
use super::costs;
use super::question::own;
use super::{Ctx, GameStore, ability_of, flex, targets, xcost};

/// The own cost and the total of ability `i` of the object in `slot`.
pub(in crate::control) fn listed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, i): (u16, u8),
    a: &mut Asked,
) -> Result<(), Skip> {
    let prog = cx.env.derive.prog;
    let ab = ability_of(cx.g, &*cx.d, prog, slot, i).ok_or(Skip::NoPlay)?;
    of(cx, (seat, slot), &ab, a)
}

/// [`listed`], of ability `ab` of that object.
pub(in crate::control) fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    a: &mut Asked,
) -> Result<(), Skip> {
    if ab
        .costs
        .iter()
        .any(|l| l.kind == spell_legs::MANA_COST_OF_SOURCE)
    {
        return Err(Skip::Leg(spell_legs::MANA_COST_OF_SOURCE));
    }
    let least = least_x(cx, (seat, slot), ab)?;
    let reduced = |l: &Leg| matches!(l.kind, leg::REDUCE_EACH | leg::REDUCE_IF);
    let mut total = if ab.costs.iter().any(reduced) || costs::reduce::is_boast(ab) {
        costs::reduce::cost(cx, seat, slot, ab)
    } else {
        ab.cost
    };
    xcost::add(ab, least, &mut total);
    a.add_symbols(flex::symbol_legs(ab), &mut total)?;
    let admit = crate::control::admit::listing(cx, seat, slot, Some(ab))?;
    a.set_total(total, admit);
    let mut spent = costs::spent(cx, (seat, slot), ab);
    if spent && costs::could_tap_own(ab) {
        (a.beside, spent) = (!a.beside, !a.beside);
    }
    own(cx, (seat, slot, spent, None, None), ab, a)?;
    match super::stages::helps(ab) {
        Some(n) => help(cx, seat, (slot, TapPay::ability(n, (slot, ab.tap))), a),
        None => Ok(()),
    }
}

/// The X of the mana cost of `ab` that is asked about: it is announced once the ability is begun, so an
/// ability can be paid for if it can with the least X that leaves its targets legal (CR 107.3a, 601.2b,
/// 601.2c, 602.2b). A part of the cost that reads X is not in the question.
fn least_x<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    ab: &Ability<'_>,
) -> Result<u8, Skip> {
    if !ab.costs.iter().any(|l| l.kind == leg::X_MANA) {
        return Ok(0);
    }
    let no = Skip::Leg(leg::X_MANA);
    if xcost::tap_x(ab) || xcost::reads_x(ab) {
        return Err(no);
    }
    targets::least_x(cx, at, ab).ok().flatten().ok_or(no)
}
