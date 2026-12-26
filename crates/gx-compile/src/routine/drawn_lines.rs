//! `gx-compile::routine::drawn_lines`: the lines of a draw whose drawn card(s)
//! a later step reads, and of revealing them (CR 121.2, 121.6c, 614.11, 701.20a).

use super::{Compiled, Refusal, Text, player, sacrifice};
use gx_ir::filter::{Filter, ObjSet};
use gx_ir::value::Value;

/// `DRAW seat, #1; DRAWN rN` for a single-card draw whose drawn card a later
/// instruction reads, or a loop of `k` individual `DRAW seat, #1; DRAWN rT;
/// SET_ADD sK, rT, #0` steps for a multi-card draw so each draw is replaced
/// individually and only unreplaced drawn cards enter `sK` (CR 121.2, 121.6c,
/// 614.11).
pub(super) fn drawn_line(
    p: &gx_ir::filter::PlayerSet,
    n: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let gx_ir::filter::PlayerSet::One(who) = p else {
        return Err(sacrifice::THIS_WAY.into());
    };
    let Value::Fixed(k) = *n else {
        return Err(sacrifice::THIS_WAY.into());
    };
    if k < 1 || t.batched {
        return Err(sacrifice::THIS_WAY.into());
    }
    c.library = true;
    if k == 1 {
        let seat = player(who, t)?;
        t.lines.push(format!("DRAW {seat}, #1"));
        let reg = t.reg()?;
        // Test-only wrong compile (docs/hld/16-scenarios.md, "Oracle faces"):
        // omits `DRAWN`, so the follow-up action never sees the drawn card.
        if crate::toggle::on("drawn-op-omitted") {
            t.lines.push(format!("LOAD r{reg}, #0"));
        } else {
            t.lines.push(format!("DRAWN r{reg}"));
        }
        sacrifice::record_drawn(t, reg);
        return Ok(());
    }
    let Ok(k) = u16::try_from(k) else {
        return Err(sacrifice::THIS_WAY.into());
    };
    let set_reg = sacrifice::free_set(t, "draw")?;
    let mark = t.next;
    let seat = player(who, t)?;
    let left = t.reg()?;
    let card = t.reg()?;
    t.lines.push(format!("SET_OP s{set_reg}, s{set_reg}, #0"));
    t.lines.push(format!("LOAD r{left}, #{k}"));
    let head = t.pc();
    t.lines.push(format!("DRAW {seat}, #1"));
    if crate::toggle::on("drawn-op-omitted") {
        t.lines.push(format!("LOAD r{card}, #0"));
    } else {
        t.lines.push(format!("DRAWN r{card}"));
    }
    t.lines.push(format!("SET_ADD s{set_reg}, r{card}, #0"));
    t.lines.push(format!("SUB r{left}, r{left}, #1"));
    t.lines.push(format!("JUMP_IF r{left}, #{head}"));
    c.regs = c.regs.max(t.next);
    t.next = mark;
    sacrifice::record_this_way_reg(t, set_reg);
    Ok(())
}

/// `REVEAL rN, #255` for a drawn card (CR 701.20a, 121.6c), `REVEAL` over a
/// set register of drawn cards, or `REVEAL {o}, #255` for each card in a
/// player's hand (CR 701.20a).
pub(super) fn reveal_line(s: &ObjSet, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let mask = super::library::look::reveal_mask();
    if let ObjSet::Zone {
        zone: gx_ir::filter::Zone::Hand,
        players: Some(gx_ir::filter::PlayerSet::One(_)),
        filter: Filter::Any | Filter::Card,
    } = s
    {
        return super::each_obj(s, false, false, t, c, |o| format!("REVEAL {o}, #{mask}"));
    }
    if let ObjSet::MovedWhere(k, f) = s {
        return super::mill_this_way::each_moved(*k, f, false, c, t, |o| {
            format!("REVEAL {o}, #{mask}")
        });
    }
    let ObjSet::Moved(k) = s else {
        return Err("compile:reveal set".into());
    };
    if let Some(reg) = sacrifice::drawn_reg(*k, t) {
        t.lines.push(format!("REVEAL r{reg}, #{mask}"));
        return Ok(());
    }
    super::mill_this_way::each_moved(*k, &Filter::Any, false, c, t, |o| {
        format!("REVEAL {o}, #{mask}")
    })
    .map_err(|_| Refusal::from("compile:reveal set"))
}
