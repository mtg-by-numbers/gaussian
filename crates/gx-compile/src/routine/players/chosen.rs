//! `gx-compile::routine::players::chosen`: "each player chooses cards from
//! their hand and moves them" (CR 101.4, 608.2d): every seat chooses in turn
//! order, then all the chosen cards move at once.
//!
//! | IR body | Ops |
//! |---|---|
//! | one `ChooseCards { player: bound seat, set: that seat's hand or graveyard, to: hand, graveyard, exile or (one card) library }` | `SET_OP sP, sP, #0`; `FOR_EACH_SEAT r, #seats, #e`, the seat's `CHOOSE_HAND`, `SET_OP sP, s, #2`, `NEXT`; `MOVE_SET sP, #zone, #cause` |
//!
//! `sP` is a set register no earlier line names; a seat's pick waits there
//! while the next seat chooses, so a later chooser sees none of the earlier
//! moves. Several cards a seat puts into its library refuse by name (their
//! order is its owner's to choose, CR 401.4, and the union has no owner).
//! Any other body keeps `players::line`'s loop.

use super::super::{Compiled, Text, put_from_hand, sacrifice};
use crate::filter::Refusal;
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerRef;
use gx_ir::players::{ForEach, Seats};
use gx_prog::filter::seats;

/// Compiles `x` as one round of choices and one simultaneous move when its
/// body has that shape; `Ok(false)` leaves `x` to the loop of `players::line`.
pub(super) fn line(x: &ForEach, c: &mut Compiled, t: &mut Text<'_>) -> Result<bool, Refusal> {
    let [Effect::ChooseCards(pick)] = &x.body[..] else {
        return Ok(false);
    };
    if pick.player != PlayerRef::Bound(x.binding) || t.batched {
        return Ok(false);
    }
    let Some(dest) = pick.to else {
        return Ok(false);
    };
    let (zone, cause, _) = put_from_hand::set_move(dest, pick.n, c)?;
    let Some(all) = (1..6).find(|&i| !sacrifice::names_set(t, i)) else {
        return Err("engine:each player chooses cards beside a set register".into());
    };
    let code = match x.seats {
        Seats::All => seats::ALL,
        Seats::Opponents => seats::OPPONENTS,
    };
    // Wrong compile (scenario mutant, CR 101.4): each seat's cards move
    // before the next one chooses.
    let in_turn = crate::toggle::on("each-choose-move-in-turn");
    let mark = t.next;
    t.lines.push(format!("SET_OP s{all}, s{all}, #0"));
    let s = t.reg()?;
    let body_mark = t.next;
    let head = t.pc();
    t.lines.push(String::new());
    let mut one = (**pick).clone();
    one.player = PlayerRef::Target(s);
    let gather = if in_turn { None } else { Some(all) };
    put_from_hand::cards_into(&one, gather, c, t)?;
    t.release(body_mark, c);
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    t.lines[head] = format!("FOR_EACH_SEAT r{s}, #{code}, #{end}");
    t.release(mark, c);
    if !in_turn {
        t.lines.push(format!("MOVE_SET s{all}, #{zone}, #{cause}"));
    }
    Ok(true)
}
