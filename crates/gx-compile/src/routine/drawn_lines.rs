//! `gx-compile::routine::drawn_lines`: the lines of a draw whose drawn cards a
//! later step reads, and of revealing them (CR 121.2, 121.6c, 614.11, 701.20a).

use super::results::{self, Place};
use super::{Compiled, Refusal, Text, mill_this_way, player, sacrifice};
use gx_ir::filter::{Filter, ObjSet, PlayerSet, Zone};
use gx_ir::value::Value;

/// A fixed-count draw whose drawn cards a later instruction reads: one card in a
/// register, or a loop of single draws that puts each card drawn in a set, since each
/// is drawn, and may be replaced, on its own (CR 121.2, 121.6c, 614.11).
pub(super) fn drawn_line(
    p: &PlayerSet,
    n: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let (PlayerSet::One(who), Value::Fixed(n)) = (p, n) else {
        return Err(results::THIS_WAY.into());
    };
    let Some(n) = u8::try_from(*n).ok().filter(|n| *n > 0 && !t.batched) else {
        return Err(results::THIS_WAY.into());
    };
    c.library = true;
    if n == 1 {
        let seat = player(who, t)?;
        let reg = one(&seat, t)?;
        results::leave(t, t.this_way.at, Place::Card(reg));
        return Ok(());
    }
    let set = sacrifice::free_set(t, "draw")?;
    let mark = t.next;
    let seat = player(who, t)?;
    let left = t.reg()?;
    t.lines.push(format!("SET_OP s{set}, s{set}, #0"));
    t.lines.push(format!("LOAD r{left}, #{n}"));
    let head = t.pc();
    let card = one(&seat, t)?;
    t.lines.push(format!("SET_ADD s{set}, r{card}, #0"));
    t.lines.push(format!("SUB r{left}, r{left}, #1"));
    t.lines.push(format!("JUMP_IF r{left}, #{head}"));
    c.regs = c.regs.max(t.next);
    t.next = mark;
    results::leave(t, t.this_way.at, Place::Set(set));
    Ok(())
}

/// `DRAW seat, #1; DRAWN rN`: one draw, and the card drawn (0 when it was replaced).
fn one(seat: &str, t: &mut Text<'_>) -> Result<u8, Refusal> {
    t.lines.push(format!("DRAW {seat}, #1"));
    let reg = t.reg()?;
    // Test-only wrong compile (docs/hld/16-scenarios.md, "Oracle faces"):
    // omits `DRAWN`, so the follow-up action never sees the drawn card.
    if crate::toggle::on("drawn-op-omitted") {
        t.lines.push(format!("LOAD r{reg}, #0"));
    } else {
        t.lines.push(format!("DRAWN r{reg}"));
    }
    Ok(reg)
}

/// Collects a hand set into a free set register, runs `op` on each card in one
/// batch, captures any read properties, and records the set for later `this_way`
/// readers (CR 701.20a, 701.20e, 608.2c).
pub(in crate::routine) fn hand_this_way(
    hand: &ObjSet,
    kind: &'static str,
    op: &str,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if t.batched {
        return Err(results::THIS_WAY.into());
    }
    let set = sacrifice::free_set(t, kind)?;
    t.lines.push(format!("SET_OP s{set}, s{set}, #0"));
    let mark = t.next;
    mill_this_way::collect_into(hand, set, c, t)?;
    c.regs = c.regs.max(t.next);
    t.next = mark;
    let r = t.reg()?;
    super::library::look::each_in(set, r, op, t);
    sacrifice::capture(set, true, t)?;
    sacrifice::record_this_way_reg(t, set);
    Ok(())
}

/// `REVEAL` of the drawn card, of each card of a draw's set, or of each card in a
/// player's hand (CR 701.20a, 121.6c).
pub(super) fn reveal_line(s: &ObjSet, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let mask = super::library::look::reveal_mask();
    let show = |o: &str| format!("REVEAL {o}, #{mask}");
    if let ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(_)),
        filter: Filter::Any | Filter::Card,
    } = s
    {
        if t.this_way.read() {
            return hand_this_way(s, "reveal", &format!("REVEAL {{o}}, #{mask}"), c, t);
        }
        return super::each_obj(s, false, false, t, c, |o| show(o));
    }
    if let Some(reg) = results::plain(s).and_then(|r| r.card(t)) {
        t.lines.push(show(&format!("r{reg}")));
        return Ok(());
    }
    if let ObjSet::One(oref @ gx_ir::filter::ObjRef::Target(_)) = s {
        let oref = if crate::toggle::on("direct-reveal-shows-source") {
            gx_ir::filter::ObjRef::Source
        } else {
            *oref
        };
        return super::members::one_obj(oref, false, false, t, |o| show(o));
    }
    let left = results::as_set(s, t).filter(|(k, _)| results::has_set(usize::from(*k), t));
    let Some((k, f)) = left else {
        return Err("compile:reveal set".into());
    };
    mill_this_way::each_moved(k, f, false, c, t, |o| show(o))
}
