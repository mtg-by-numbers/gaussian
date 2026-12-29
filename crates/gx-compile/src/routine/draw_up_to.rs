//! `gx-compile::routine::draw_up_to`: "a player draws up to N cards" as the
//! ability resolves (CR 121.2, 608.2d; `Effect::DrawUpTo`).
//!
//! | Effect | Ops | CR |
//! |---|---|---|
//! | `DrawUpTo { player, n }` | `CHOOSE_VALUE rD, #(OPTION_BASE + n + 1 \| OPTION_LIVE \| OPTION_DRAWS), <player>`, `DRAW <player>, rD` | 121.2, 608.2d, 800.4a |
//!
//! One decision with the answers 0 to `n`, asked of the player who draws (not
//! the controller unless they are the same seat); `rD` is the answer, so the
//! draw is as many cards as chosen, one at a time. A player who left is not
//! asked (`OPTION_LIVE`, CR 800.4g would pass the choice on, but no answer could change the draw)
//! and delivers no answer, so `rD` stays 0 and the `DRAW` of a departed seat does nothing
//! (CR 800.4a). An answer of 0 draws nothing: no `Draw` event is made.
//! A number of cards that the player may not draw is not offered (`OPTION_DRAWS`, CR 121.2b, 121.3).
//! For each player, every seat is asked before any seat draws (CR 608.2e,
//! [`players::draws`](super::players)). Refused: a count that is not a fixed number from 1 to `OPTION_BARS - 1`, and
//! a position inside a union batch (the choice would split it).

use gx_ir::filter::PlayerRef;
use gx_ir::value::Value;
use gx_prog::op::{OPTION_BASE, OPTION_DRAWS, OPTION_LIVE};

use super::{Compiled, Text, value};
use crate::filter::Refusal;

/// Emits the choice and the draw (module docs).
pub(super) fn line(
    player: &PlayerRef,
    n: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let seat = value::player(player, t)?;
    let d = ask(&seat, n, c, t)?;
    draw(&seat, n, d, t);
    Ok(())
}

/// Asks the player `seat` for a number of cards from 0 to `n`, into the
/// register returned.
pub(super) fn ask(
    seat: &str,
    n: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<u8, Refusal> {
    let Value::Fixed(n) = *n else {
        return Err("engine:draw up to a computed number".into());
    };
    let answers = u16::try_from(n).ok().and_then(|n| n.checked_add(1));
    let Some(answers) = answers.filter(|a| (2..=gx_prog::op::OPTION_BARS).contains(a)) else {
        return Err("engine:draw up to this many".into());
    };
    if t.batched {
        return Err("engine:draw up to inside a batch".into());
    }
    c.library = true;
    let d = t.reg()?;
    // Wrong compile (`mutant::draw_up_to`): the controller is asked, not the
    // player who draws.
    let asked = if crate::toggle::on("draw-up-to-asks-the-controller") {
        "ctx.controller"
    } else {
        seat
    };
    if crate::toggle::on("split-found-choice-skipped") {
        // Wrong compile (rule-wide `MayForced`, CR 608.2d): never asked, so the
        // most is taken.
        t.lines.push(format!("LOAD r{d}, #{}", answers - 1));
    } else {
        t.lines.push(format!(
            "CHOOSE_VALUE r{d}, #{}, {asked}",
            (OPTION_BASE + answers) | OPTION_LIVE | OPTION_DRAWS
        ));
    }
    Ok(d)
}

/// The draw of the number in register `d` by the player `seat`.
pub(super) fn draw(seat: &str, n: &Value, d: u8, t: &mut Text<'_>) {
    // Wrong compile (`mutant::draw_up_to`): the answer is ignored, all N are drawn.
    match n {
        Value::Fixed(n) if crate::toggle::on("draw-up-to-draws-all") => {
            t.lines.push(format!("DRAW {seat}, #{n}"));
        }
        _ => t.lines.push(format!("DRAW {seat}, r{d}")),
    }
}
