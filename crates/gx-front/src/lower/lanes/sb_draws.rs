//! `gx-front::lower::lanes::sb_draws`: "the number of cards you've drawn this
//! turn" (CR 121.2, 500.4), a reason the single-blocker census ranked
//! (sb-run16).
//!
//! | Number | Lowers to |
//! |---|---|
//! | `EventHistory { event: Player { event: Draws, players: One(p), objects: null }, measure: Occurrences, window: ThisTurn }` | [`Expr::TurnHistory`]`(One(p), `[`History::Draws`]`)` |
//!
//! Each card drawn is one draw (CR 121.2), so the count of this turn's draw
//! events is the seat's `DRAWS` tally, which the engine already keeps. The
//! player is the controller ("you've drawn", CR 109.5) or one the ability
//! names ("the number of cards they've drawn", a target player): whatever
//! `filter::player_ref` lowers. "If you've drawn two or more cards this turn"
//! is a `Compare` of that number, so it needs no hook of its own. Any other
//! measure, window, player set or an object filter refuses by shape; another
//! event is left to the other lanes.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::player_ref;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::arith::{Expr, History};
use gx_ir::filter::PlayerSet;
use gx_ir::value::Value as Num;

/// The parser kinds this lane lowers: none of its own (`Expr::EventHistory`
/// is already a lowered kind).
pub const KINDS: &[&str] = &[];

/// This lane's hooks: the draw count as a number.
pub const HOOKS: Hooks = Hooks {
    number: Some(number),
    ..Hooks::NONE
};

/// The member `k` of object `v`, null when absent.
fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// An `EventHistory` of a player's draws, or `None` for any other number.
fn number(v: &Value) -> Answer<Num> {
    if kind(v) != Some("EventHistory") {
        return None;
    }
    let h = args(v);
    let p = at(h, "event").get("Player")?;
    if at(p, "event").str() != Some("Draws") {
        return None;
    }
    Some(draws(h, p).map(|e| Num::Expr(Box::new(e))))
}

/// The this-turn count of the cards one player drew (CR 121.2, 500.4).
fn draws(h: &Value, p: &Value) -> Result<Expr, Refusal> {
    if at(h, "measure").str() != Some("Occurrences") {
        return Err(shape("history measure"));
    }
    if at(h, "window").str() != Some("ThisTurn") {
        return Err(shape("history window"));
    }
    if !at(p, "objects").is_null() {
        return Err(shape("history draw filter"));
    }
    let one = at(p, "players");
    if kind(one) != Some("One") {
        return Err(shape("history draw players"));
    }
    let who = if crate::toggle::on("draw-history-every-seat") {
        PlayerSet::All
    } else {
        PlayerSet::One(player_ref(args(one))?)
    };
    Ok(Expr::TurnHistory(who, History::Draws))
}
