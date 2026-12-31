//! `gx-core::control::activate::question_listed`: an activation that is not begun yet, its total
//! and its own cost read into a question for the payment judge (CR 602.2b, 118.3).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_prog::spell::{self, Ability, leg};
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
    // CR 113.10, 201.5a: a part that takes the object that gave the ability has to know which one that is.
    if spell::takes_giver(ab.costs) {
        return costs::with_giver(cx, slot, &ab, |cx| of(cx, (seat, slot), &ab, a));
    }
    of(cx, (seat, slot), &ab, a)
}

/// [`listed`], of ability `ab` of that object.
pub(in crate::control) fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    a: &mut Asked,
) -> Result<(), Skip> {
    let admit = crate::control::admit::listing(cx, seat, slot, Some(ab))?;
    priced(cx, (seat, slot), ab, admit, a)
}

/// [`of`], for the restricted mana that `admit` has.
pub(in crate::control) fn priced<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    admit: u128,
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
    let mut total = costs::reduce::total(cx, seat, slot, ab)?;
    xcost::add(ab, least, &mut total);
    a.add_symbols(flex::symbol_legs(ab), &mut total)?;
    costs::reduce::refloor(&xcost::kept_at(ab, least), &mut total);
    a.set_total(total, admit);
    let mut spent = costs::spent(cx, (seat, slot), ab);
    if spent && costs::could_tap_own(ab) {
        (a.beside, spent) = (!a.beside, !a.beside);
    }
    let who = (seat, slot, spent, None, None);
    xcost::resolved(ab, least, |one| {
        own(cx, who, one, a)?;
        match super::stages::helps(one) {
            Some(n) => help(cx, seat, (slot, TapPay::ability(n, (slot, ab.tap))), a),
            None => Ok(()),
        }
    })
}

/// The X of `ab` that is asked about: it is announced once the ability is begun, so an ability can be paid
/// for if it can with the least X that leaves its targets legal (CR 107.3a, 601.2b, 601.2c, 602.2b). An `{X}` beside
/// a part whose objects compare with X is not in the question.
fn least_x<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    ab: &Ability<'_>,
) -> Result<u8, Skip> {
    let mana = ab.costs.iter().any(|l| l.kind == leg::X_MANA);
    if !mana && !xcost::tap_x(ab) {
        return Ok(0);
    }
    let no = Skip::Leg(leg::X_MANA);
    if mana && xcost::reads_x(ab) {
        return Err(no);
    }
    targets::least_x(cx, at, ab).ok().flatten().ok_or(no)
}
