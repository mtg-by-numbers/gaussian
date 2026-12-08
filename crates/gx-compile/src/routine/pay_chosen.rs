//! `gx-compile::routine::pay_chosen`: "you may put a card milled this way into your hand" as a payment (CR 118.12, 608.2c, 701.17a).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Pay` of one `Move { MovedWhere(i, f), 1, Hand }` after the controller's mill `i` | the pick of `ChooseCards { You, MovedWhere(i, f), 1, up to, Hand }` (`put_from_hand::cards`: one `CHOOSE_HAND` pick list with the milled cards that pass `f`, or none, then `MOVE_SET`); `COUNT_SET rK, sN, #0` after it, so `rK` is 1 when a card moved and 0 when none did | 118.12, 608.2c, 701.17a |
//! | `Pay` of one `Discard { 1, f, random: false }` (CR 701.9a: "you may discard a card. If you do, ...") | one `CHOOSE_HAND` pick list of the controller's hand cards that pass `f`, a pick each, and a decline ("up to one"); `MOVE_SET sN, #3, #4` discards the pick; `COUNT_SET rK, sN, #0` | 118.12, 608.2d, 701.9a |
//! | `Cond::Paid(n)`, `n` this payment's effect index | a copy of `rK` (`pay::cond`) | 608.2c |
//!
//! The payment has no `PAY_COST` ops: what is paid is the pick, which the
//! chooser may decline (CR 118.12). Any other shape of a payment from a mill's
//! cards (several cards, another destination, another player's mill, a
//! mandatory payment) keeps its refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, Text, filter_ref_regs, player, put_from_hand, sacrifice};
use crate::filter::Refusal;
use gx_ir::cost::CostPart;
use gx_ir::effect::{ChooseCards, Destination};
use gx_ir::filter::{Filter, ObjSet, PlayerRef};
use gx_ir::pay::Pay;

/// Compiles `x` when it is the payment of one card from among the cards the
/// controller's mill took (see the module docs); `None` for any other payment.
pub(super) fn line(x: &Pay, c: &mut Compiled, t: &mut Text<'_>) -> Option<Result<(), Refusal>> {
    if let [
        CostPart::Discard {
            count: 1,
            filter,
            random: false,
        },
    ] = x.cost.parts.as_slice()
        && !crate::toggle::on("may-set-yes-no")
        && c.adds.is_empty()
        && !t.batched
    {
        return Some(discard(filter, c, t));
    }
    let [
        CostPart::Move {
            set: ObjSet::MovedWhere(k, f),
            count: 1,
            to: Destination::Hand,
        },
    ] = x.cost.parts.as_slice()
    else {
        return None;
    };
    if !t.this_way.yours(*k) {
        return None;
    }
    let pick = ChooseCards {
        player: PlayerRef::You,
        set: ObjSet::MovedWhere(*k, f.clone()),
        n: 1,
        upto: true,
        to: Some(Destination::Hand),
        tapped: false,
    };
    Some(emit(&pick, c, t))
}

/// "You may discard a card" as a payment (CR 118.12, 701.9a): one pick list of
/// the hand cards that pass `filter` with a decline, no yes or no before it
/// (CR 608.2d); the discard is the pick, and `rK` counts the cards that moved.
fn discard(filter: &Filter, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let n = super::pay::ordinal(t);
    let set = sacrifice::free_set(t, "discard")?;
    let f = filter_ref_regs(c, filter, t)?;
    let seat = player(&PlayerRef::You, t)?;
    let k = t.reg()?;
    let word = put_from_hand::choose_word(1, true, false);
    t.lines.push(format!("ADD r{k}, {seat}, #{word}"));
    t.lines.push(format!("CHOOSE_HAND r{set}, {f}, r{k}"));
    // CR 701.9a: the card goes to its owner's graveyard with cause discard.
    t.lines.push(format!("MOVE_SET s{set}, #3, #4"));
    let paid = t.reg()?;
    t.lines.push(format!("COUNT_SET r{paid}, s{set}, #0"));
    // `Cond::Paid` numbers the ability's payments, not its effects.
    t.chosen_pays.push((n, paid));
    Ok(())
}

/// The pick, then the register that says a card moved.
fn emit(pick: &ChooseCards, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    put_from_hand::cards(pick, c, t)?;
    let Some(set) = t.lines.last().and_then(|l| {
        l.strip_prefix("MOVE_SET s")?
            .split(',')
            .next()?
            .parse::<u8>()
            .ok()
    }) else {
        return Err("compile:payment pick".into());
    };
    let paid = t.reg()?;
    // Test-only wrong compile (CR 118.12): the payment reads as made though
    // the chooser took none.
    if crate::toggle::on("chosen-pay-always-paid") {
        t.lines.push(format!("LOAD r{paid}, #1"));
    } else {
        t.lines.push(format!("COUNT_SET r{paid}, s{set}, #0"));
    }
    t.chosen_pays.push((t.this_way.at, paid));
    Ok(())
}
