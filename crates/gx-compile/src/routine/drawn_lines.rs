//! `gx-compile::routine::drawn_lines`: the lines of a single-card draw whose card a
//! later step reads, and of revealing it, moved unchanged out of `routine.rs` for
//! its line cap.

use super::results::{self, Place};
use super::{Compiled, Refusal, Text, player};
use gx_ir::filter::ObjSet;
use gx_ir::value::Value;

/// `DRAW seat, #1; DRAWN rN` for a single-card draw whose drawn card a later
/// instruction reads (CR 121.6c, 614.11b).
pub(super) fn drawn_line(
    p: &gx_ir::filter::PlayerSet,
    n: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let gx_ir::filter::PlayerSet::One(who) = p else {
        return Err(results::THIS_WAY.into());
    };
    if *n != Value::Fixed(1) || t.batched {
        return Err(results::THIS_WAY.into());
    }
    c.library = true;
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
    results::leave(t, t.this_way.at, Place::Card(reg));
    Ok(())
}

/// `REVEAL rN, #255` for a drawn card (CR 701.20a, 121.6c), or `REVEAL {o}, #255`
/// for each card in a player's hand (CR 701.20a).
pub(super) fn reveal_line(s: &ObjSet, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if let ObjSet::Zone {
        zone: gx_ir::filter::Zone::Hand,
        players: Some(gx_ir::filter::PlayerSet::One(_)),
        filter: gx_ir::filter::Filter::Any | gx_ir::filter::Filter::Card,
    } = s
    {
        return super::each_obj(s, false, false, t, c, |o| {
            format!("REVEAL {o}, #{}", super::library::look::reveal_mask())
        });
    }
    let ObjSet::Moved(k) = s else {
        return Err("compile:reveal set".into());
    };
    let Some(reg) = results::card_at(usize::from(*k), t) else {
        return Err("compile:reveal set".into());
    };
    t.lines.push(format!(
        "REVEAL r{reg}, #{}",
        super::library::look::reveal_mask()
    ));
    Ok(())
}
