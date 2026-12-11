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
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::pay::Pay;

/// Compiles `x` when it is an optional single-object choice payment (milled
/// card, discard, tap, sacrifice, or single-object move; CR 118.12, 608.2d);
/// `None` for any other payment.
pub(super) fn line(x: &Pay, c: &mut Compiled, t: &mut Text<'_>) -> Option<Result<(), Refusal>> {
    if let [part] = x.cost.parts.as_slice()
        && !crate::toggle::on("may-set-yes-no")
        && c.adds.is_empty()
        && !t.batched
        && let Some(r) = single_pick(part, c, t)
    {
        return Some(r);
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

/// Single-object optional payments compiled as one pick list with `DONE`
/// (CR 118.12, 608.2d): discard, tap untapped, sacrifice, or zone move of 1.
fn single_pick(part: &CostPart, c: &mut Compiled, t: &mut Text<'_>) -> Option<Result<(), Refusal>> {
    let you = |p: &Option<PlayerSet>| p.is_none() || *p == Some(PlayerSet::One(PlayerRef::You));
    let hw = |gy| put_from_hand::choose_word(1, true, gy);
    let ow = sacrifice::CHOOSE_OBJ_UPTO;
    let dst = |to| {
        if to == Destination::Hand {
            (1, 0)
        } else {
            (5, 3)
        }
    };
    let spec = match part {
        CostPart::TapUntapped {
            count: 1,
            set:
                ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players,
                    filter,
                },
        } if you(players) => return Some(tap_one(filter, c, t)),
        CostPart::Discard {
            count: 1,
            filter,
            random: false,
        } => (filter, "CHOOSE_HAND", hw(false), (3, 4), "discard"),
        CostPart::Sacrifice {
            set:
                ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players,
                    filter,
                },
            count: 1,
        } if you(players) => (filter, "CHOOSE_OBJ", ow, (3, 2), "sacrifice"),
        CostPart::Move {
            set:
                ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players,
                    filter,
                },
            count: 1,
            to: to @ (Destination::Hand | Destination::Exile),
        } if you(players) => (filter, "CHOOSE_OBJ", ow, dst(*to), "move"),
        CostPart::Move {
            set:
                ObjSet::Zone {
                    zone: z @ (Zone::Graveyard | Zone::Hand),
                    players: Some(PlayerSet::One(PlayerRef::You)),
                    filter,
                },
            count: 1,
            to: to @ (Destination::Exile | Destination::Hand),
        } if *z == Zone::Graveyard || *to == Destination::Exile => (
            filter,
            "CHOOSE_HAND",
            hw(*z == Zone::Graveyard),
            dst(*to),
            "move",
        ),
        _ => return None,
    };
    Some(move_one(spec.0, spec.1, spec.2, spec.3, spec.4, c, t))
}

/// Emits an optional single-object pick (`CHOOSE_OBJ` or `CHOOSE_HAND` up to 1)
/// and returns `(pay_ordinal, set_reg, paid_reg, scratch_mark)`.
fn pick_one(
    filter: &Filter,
    op: &str,
    word: u32,
    what: &str,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(usize, u8, u8, u8), Refusal> {
    let n = super::pay::ordinal(t);
    let set = sacrifice::free_set(t, what)?;
    let paid = t.reg()?;
    let mark = t.next;
    let f = filter_ref_regs(c, filter, t)?;
    let seat = player(&PlayerRef::You, t)?;
    let k = t.reg()?;
    t.lines.push(format!("ADD r{k}, {seat}, #{word}"));
    t.lines.push(format!("{op} r{set}, {f}, r{k}"));
    t.next = mark;
    Ok((n, set, paid, mark))
}

/// Optional single-object pick + `MOVE_SET` + `COUNT_SET` into `t.chosen_pays`.
fn move_one(
    filter: &Filter,
    op: &str,
    word: u32,
    (zone, cause): (u16, u8),
    what: &str,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let (n, set, paid, _) = pick_one(filter, op, word, what, c, t)?;
    t.lines.push(format!("MOVE_SET s{set}, #{zone}, #{cause}"));
    t.lines.push(format!("COUNT_SET r{paid}, s{set}, #0"));
    t.chosen_pays.push((n, paid));
    Ok(())
}

/// Optional single-permanent tap (`CHOOSE_OBJ` up to one over untapped + `TAP` batch).
fn tap_one(filter: &Filter, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let untapped = Filter::Not(Box::new(Filter::Tapped));
    let fl = match filter {
        x if *x == untapped => filter.clone(),
        Filter::AllOf(v) if v.contains(&untapped) => filter.clone(),
        Filter::AllOf(v) => Filter::AllOf(v.iter().cloned().chain([untapped]).collect()),
        other => Filter::AllOf(vec![other.clone(), untapped]),
    };
    let (n, set, paid, mark) =
        pick_one(&fl, "CHOOSE_OBJ", sacrifice::CHOOSE_OBJ_UPTO, "tap", c, t)?;
    t.lines.push(format!("COUNT_SET r{paid}, s{set}, #0"));
    let o = t.reg()?;
    t.lines.push("BATCH_OPEN".into());
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("TAP r{o}"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    t.lines.push("BATCH_CLOSE".into());
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s{set}, #{end}");
    }
    t.next = mark;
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
