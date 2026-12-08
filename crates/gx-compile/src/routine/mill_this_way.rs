//! `gx-compile::routine::mill_this_way`: "if a land card was milled this way"
//! (CR 701.17a, 608.2c, 400.7j) as routine ops.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Mill(One(p), n)` effect `i` that a later `MovedWhere(i, f)` reads | `TAKE_TOP sN, seat, n`; `MOVE_SET sN, #(graveyard, in library order), #5`: one batch with cause mill, the top card first as `MILL` does, and `sN` then holds the cards that reached the graveyard | 701.17a, 400.7j |
//! | `Count(MovedWhere(i, f))` after it | `LOAD rA, #0`; `FOR_EACH_IN rO, sN, #end`; `TEST rT, #(graveyard and f), rO`; `ADD rA, rA, rT`; `NEXT`; the count is `rA` (a milled card a replacement sent elsewhere is not in the graveyard and is not counted) | 608.2c, 400.7j, 701.17a |
//!
//! | `Count(MovedWhere(i, f))` after a `Move` ("for each creature card exiled this way") | the same loop with `f` alone: the set `MOVE_SET` left holds only the cards that arrived | 608.2c, 400.7j, 614.1a |
//! | `ChooseCards { set: MovedWhere(i, f), to }` after it | `CHOOSE_HAND sN, #f, rK` with the set bit of the count word (candidates: the milled cards in the chooser's graveyard that pass `f`; the picks replace `sN`); `MOVE_SET sN, #zone, #cause` (`put_from_hand::cards`) | 608.2c, 608.2d, 701.17a |
//!
//! `MovedWhere` anywhere but a count or a choice by the controller of cards they milled, a mill of several players, one in a
//! batch, and a count of a mill that left no set register refuse
//! `compile:this way set`: limitations of this compile, not rules.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, Text, amount, dest, filter_ref, player, sacrifice};
use crate::filter::Refusal;
use gx_ir::effect::Destination;
use gx_ir::filter::{Filter, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::value::Value;
use gx_prog::filter::{prop, seats};

/// `MOVE_SET`'s zone operand: the graveyard (3), cards moved in library order
/// (`gx-core::exec::position::IN_LIBRARY_ORDER`, bit 4 of the position byte).
const GRAVEYARD_IN_ORDER: u16 = 0x10 << 8 | 3;
/// `MOVE_SET`'s cause operand: `Cause::Mill` (`gx-state::zone`).
const MILL: u8 = 5;

/// Compiles `Mill(p, n)` that a later `MovedWhere` reads: the top cards go to
/// a set register, then to the graveyard as one batch that collects them
/// (CR 400.7j).
pub(super) fn line(
    p: &PlayerSet,
    n: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    emit(p, n, c, t).map(|_| ())
}

/// [`line`], returning the set register that holds the cards that reached the
/// graveyard (a reflexive trigger counts it, `routine::reflexive`).
pub(super) fn emit(
    p: &PlayerSet,
    n: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<u8, Refusal> {
    if t.batched {
        return Err(sacrifice::THIS_WAY.into());
    }
    match p {
        PlayerSet::One(who) => {
            c.library = true;
            let reg = sacrifice::free_set(t, "mill")?;
            let seat = player(who, t)?;
            let n = amount(n, c, t)?;
            t.lines.push(format!("TAKE_TOP s{reg}, {seat}, {n}"));
            t.lines
                .push(format!("MOVE_SET s{reg}, #{GRAVEYARD_IN_ORDER}, #{MILL}"));
            sacrifice::record_this_way(t);
            t.this_way.note_milled();
            if *who == PlayerRef::You {
                t.this_way.note_yours();
            }
            Ok(reg)
        }
        PlayerSet::All | PlayerSet::Opponents(PlayerRef::You) => {
            c.library = true;
            let reg = sacrifice::free_set(t, "mill")?;
            t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
            let tmp = sacrifice::free_set(t, "mill")?;
            let n = amount(n, c, t)?;
            let scope = if matches!(p, PlayerSet::All) {
                seats::ALL
            } else {
                seats::OPPONENTS
            };
            let seat = t.reg()?;
            let head = t.pc();
            t.lines.push(String::new());
            t.lines.push(format!("TAKE_TOP s{tmp}, r{seat}, {n}"));
            t.lines
                .push(format!("MOVE_SET s{tmp}, #{GRAVEYARD_IN_ORDER}, #{MILL}"));
            t.lines.push(format!("SET_OP s{reg}, s{tmp}, #2"));
            t.lines.push(format!("NEXT #{head}"));
            let end = t.pc();
            if let Some(l) = t.lines.get_mut(head) {
                *l = format!("FOR_EACH_SEAT r{seat}, #{scope}, #{end}");
            }
            sacrifice::record_this_way_reg(t, reg);
            t.this_way.note_milled();
            Ok(reg)
        }
        _ => Err(sacrifice::THIS_WAY.into()),
    }
}

/// `Count(MovedWhere(k, f))`: how many of the cards effect `k` milled pass `f`.
pub(super) fn count(
    k: u8,
    f: &Filter,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let reg = sacrifice::moved_reg(k, t)?;
    // Test-only wrong compile: the card test is dropped, every milled card counts.
    let f = if crate::toggle::on("milled-count-ignores-filter") {
        &Filter::Any
    } else {
        f
    };
    // A mill's set can hold a card a replacement sent on, so its test adds
    // the graveyard; a `MOVE_SET` of a `Move` (`sacrifice::move_this_way`)
    // holds only what arrived, wherever that is (CR 614.1a).
    let both = if t.this_way.is_milled(k) {
        Filter::AllOf(vec![Filter::Zone(Zone::Graveyard), f.clone()])
    } else {
        f.clone()
    };
    let f = filter_ref(c, &both, t.st)?;
    let (acc, o, yes) = (t.reg()?, t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{acc}, #0"));
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("TEST r{yes}, {f}, r{o}"));
    t.lines.push(format!("ADD r{acc}, r{acc}, r{yes}"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s{reg}, #{end}");
    }
    Ok(format!("r{acc}"))
}

/// `Move(MovedWhere(k, f), d)`: moves every card effect `k` milled that is
/// still in the graveyard and passes `f` to `d` (CR 608.2c, 400.7j, 701.17a).
pub(super) fn move_matching(
    k: u8,
    f: &Filter,
    d: Destination,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if !t.this_way.is_milled(k) {
        return Err(sacrifice::THIS_WAY.into());
    }
    let reg = sacrifice::moved_reg(k, t)?;
    let op = dest::move_op(d, c)?;
    // Test-only wrong compile: drop the filter and move every milled card.
    let f = if crate::toggle::on("milled-move-ignores-filter") {
        &Filter::Any
    } else {
        f
    };
    let both = Filter::AllOf(vec![Filter::Zone(Zone::Graveyard), f.clone()]);
    let flt = filter_ref(c, &both, t.st)?;
    let (o, yes) = (t.reg()?, t.reg()?);
    let wrap = !t.batched;
    if wrap {
        t.lines.push("BATCH_OPEN".into());
    }
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("TEST r{yes}, {flt}, r{o}"));
    let skip = t.pc();
    t.lines.push(String::new());
    t.lines.push(op.replace("{o}", &format!("r{o}")));
    let next = t.pc();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if wrap {
        t.lines.push("BATCH_CLOSE".into());
    }
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s{reg}, #{end}");
    }
    if let Some(l) = t.lines.get_mut(skip) {
        *l = format!("JUMP_IF_NOT r{yes}, #{next}");
    }
    Ok(())
}

/// `Sum(p, Moved(k))` (`op = "ADD"`) or `Most(p, Moved(k))` (`op = "MAX"`):
/// folds characteristic `p` over the cards effect `k` milled that are still
/// in the graveyard (CR 608.2c, 400.7j).
pub(super) fn fold(
    op: &str,
    p: Prop,
    k: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let reg = sacrifice::moved_reg(k, t)?;
    let code = match p {
        Prop::Power => prop::POWER,
        Prop::Toughness => prop::TOUGHNESS,
        Prop::ManaValue => prop::MANA_VALUE,
        Prop::ColorCount => prop::COLOR_COUNT,
    };
    let gy = filter_ref(c, &Filter::Zone(Zone::Graveyard), t.st)?;
    let (acc, o, yes, val) = (t.reg()?, t.reg()?, t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{acc}, #0"));
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("TEST r{yes}, {gy}, r{o}"));
    let skip = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("GET r{val}, r{o}, #{code}"));
    t.lines.push(format!("{op} r{acc}, r{acc}, r{val}"));
    let next = t.pc();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s{reg}, #{end}");
    }
    if let Some(l) = t.lines.get_mut(skip) {
        *l = format!("JUMP_IF_NOT r{yes}, #{next}");
    }
    Ok(format!("r{acc}"))
}
