//! `gx-compile::routine::mill_this_way`: "if a land card was milled this way"
//! (CR 701.17a, 608.2c, 400.7j) as routine ops.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Mill(One(p), n)` effect `i` that a later `MovedWhere(i, f)` reads | `TAKE_TOP sN, seat, n`; `MOVE_SET sN, #(graveyard, in library order), #5`: one batch with cause mill, the top card first as `MILL` does, and `sN` then holds the cards that reached the graveyard | 701.17a, 400.7j |
//! | `Count(MovedWhere(i, f))` after it | `LOAD rA, #0`; `FOR_EACH_IN rO, sN, #end`; `TEST rT, #(graveyard and f), rO`; `ADD rA, rA, rT`; `NEXT`; the count is `rA` (a milled card a replacement sent elsewhere is not in the graveyard and is not counted) | 608.2c, 400.7j, 701.17a |
//!
//! | `ChooseCards { set: MovedWhere(i, f), to }` after it | `CHOOSE_HAND sN, #f, rK` with the set bit of the count word (candidates: the milled cards in the chooser's graveyard that pass `f`; the picks replace `sN`); `MOVE_SET sN, #zone, #cause` (`put_from_hand::cards`) | 608.2c, 608.2d, 701.17a |
//!
//! `MovedWhere` anywhere but a count or a choice by the controller of cards they milled, a mill of several players, one in a
//! batch, and a count of a mill that left no set register refuse
//! `compile:this way set`: limitations of this compile, not rules.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, Text, amount, filter_ref, player, sacrifice};
use crate::filter::Refusal;
use gx_ir::filter::{Filter, PlayerRef, PlayerSet, Zone};
use gx_ir::value::Value;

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
    let PlayerSet::One(who) = p else {
        return Err(sacrifice::THIS_WAY.into());
    };
    if t.batched {
        return Err(sacrifice::THIS_WAY.into());
    }
    c.library = true;
    let reg = sacrifice::free_set(t, "mill")?;
    let seat = player(who, t)?;
    let n = amount(n, c, t)?;
    t.lines.push(format!("TAKE_TOP s{reg}, {seat}, {n}"));
    t.lines
        .push(format!("MOVE_SET s{reg}, #{GRAVEYARD_IN_ORDER}, #{MILL}"));
    sacrifice::record_this_way(t);
    if *who == PlayerRef::You {
        t.this_way.note_yours();
    }
    Ok(reg)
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
    let both = Filter::AllOf(vec![Filter::Zone(Zone::Graveyard), f.clone()]);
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
