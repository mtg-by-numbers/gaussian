//! `gx-front::lower::lanes::sb_draws`: "the number of cards you've drawn this
//! turn" (CR 121.2, 500.4), a reason the single-blocker census ranked
//! (sb-run16).
//!
//! | Number | Lowers to |
//! |---|---|
//! | `EventHistory { event: Player { event: Draws, players: One(p), objects: null }, measure: Occurrences, window: ThisTurn }` | [`Expr::TurnHistory`]`(One(p), `[`History::Draws`]`)` |
//! | `EventHistory { event: Object { event: LeavesBattlefield, objects: ControlledBy(One(you)) }, measure: Occurrences, window: ThisTurn }` | [`Expr::TurnHistory`]`(One(You), `[`History::LeftBattlefield`]`)` (sb-run17) |
//! | `EventHistory { event: Player { event: PlaysLand, players: One(p), objects: Any }, measure: Occurrences, window: ThisTurn }` | [`Expr::TurnHistory`]`(One(p), `[`History::LandsPlayed`]`)` (CR 305.1) |
//! | the same with `objects: AllOf[CardType(Creature), ControlledBy(One(you))]` | [`Expr::TurnHistory`]`(One(You), `[`History::CreatureLeftBattlefield`]`)` (sb-run18) |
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
//! Revolt's "a permanent you controlled left the battlefield this turn" (CR
//! 400.7) is the count of those departures, the controller's
//! `LEFT_BATTLEFIELD` tally, which gx-core's `act` writes beside each move off
//! the battlefield for the seat that controlled the permanent; "a creature you
//! controlled" reads `CREATURE_LEFT_BATTLEFIELD`, written beside it for a
//! permanent that was a creature there. Any other object filter refuses by
//! shape.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::player_ref;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::arith::{Expr, History};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::value::Value as Num;

/// The parser kinds this lane lowers: none of its own (`Expr::EventHistory`
/// is already a lowered kind).
pub const KINDS: &[&str] = &[];

/// This lane's hooks: the draw count as a number.
pub const HOOKS: Hooks = Hooks {
    number: Some(number),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// Whether `k` is the player's land-play event and every use of it in `a` is
/// the event of a this-turn history [`number`] lowers (CR 305.1): a trigger on
/// a land play is another lane's.
fn exempt(a: &Value, k: &str) -> bool {
    if k != "PlayerEvent::PlaysLand" {
        return false;
    }
    let mut n = [0u32; 2];
    plays(a, &mut n);
    n[0] > 0 && n[0] == n[1]
}

/// Counts in `v`: `[uses of the land-play event, uses inside a history]`.
fn plays(v: &Value, n: &mut [u32; 2]) {
    if let Some(items) = v.arr() {
        items.iter().for_each(|x| plays(x, n));
    }
    let Some(members) = v.obj() else {
        return;
    };
    if kind(v) == Some("EventHistory")
        && at(args(v), "event")
            .get("Player")
            .is_some_and(|p| at(p, "event").str() == Some("PlaysLand"))
    {
        n[1] += 1;
    }
    for (k, x) in members {
        if k == "Player" && at(x, "event").str() == Some("PlaysLand") {
            n[0] += 1;
        }
        plays(x, n);
    }
}

/// The member `k` of object `v`, null when absent.
fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// An `EventHistory` of a player's draws, or `None` for any other number.
pub(in crate::lower) fn number(v: &Value) -> Answer<Num> {
    if kind(v) != Some("EventHistory") {
        return None;
    }
    let h = args(v);
    if let Some(o) = at(h, "event").get("Object") {
        if at(o, "event").str() != Some("LeavesBattlefield") {
            return None;
        }
        return Some(left(h, o).map(|e| Num::Expr(Box::new(e))));
    }
    let p = at(h, "event").get("Player")?;
    let history = match at(p, "event").str()? {
        "Draws" => History::Draws,
        "PlaysLand" => History::LandsPlayed,
        _ => return None,
    };
    Some(draws(h, p, history).map(|e| Num::Expr(Box::new(e))))
}

/// The this-turn count of the cards one player drew (CR 121.2, 500.4), or of
/// the lands one player played (CR 305.1).
fn draws(h: &Value, p: &Value, history: History) -> Result<Expr, Refusal> {
    if at(h, "measure").str() != Some("Occurrences") {
        return Err(shape("history measure"));
    }
    if at(h, "window").str() != Some("ThisTurn") {
        return Err(shape("history window"));
    }
    // A land play of any land: "a land of a kind" is another number.
    let any = kind(at(p, "objects")) == Some("Any");
    if !at(p, "objects").is_null() && !(history == History::LandsPlayed && any) {
        return Err(shape("history draw filter"));
    }
    let one = at(p, "players");
    if kind(one) != Some("One") {
        return Err(shape("history draw players"));
    }
    let who = if history == History::Draws && crate::toggle::on("draw-history-every-seat") {
        PlayerSet::All
    } else {
        PlayerSet::One(player_ref(args(one))?)
    };
    Ok(Expr::TurnHistory(who, history))
}

/// The this-turn count of the permanents the controller controlled that left
/// the battlefield (CR 400.7, 500.4).
fn left(h: &Value, o: &Value) -> Result<Expr, Refusal> {
    if at(h, "measure").str() != Some("Occurrences") {
        return Err(shape("history measure"));
    }
    if at(h, "window").str() != Some("ThisTurn") {
        return Err(shape("history window"));
    }
    let objects = at(o, "objects");
    let creature = kind(objects) == Some("AllOf")
        && args(objects).arr().is_some_and(|v| {
            v.len() == 2
                && v.iter()
                    .any(|f| kind(f) == Some("CardType") && args(f).str() == Some("Creature"))
                && v.iter().any(yours)
        });
    if !creature && !yours(objects) {
        return Err(shape("history left filter"));
    }
    // Wrong compile (CR 400.7): a creature's departure read as any permanent's.
    let h = if creature && !crate::toggle::on("creature-left-any-permanent") {
        History::CreatureLeftBattlefield
    } else {
        History::LeftBattlefield
    };
    // Wrong compile (CR 701.8a): every seat's departures summed.
    let who = if crate::toggle::on("left-history-every-seat") {
        PlayerSet::All
    } else {
        PlayerSet::One(PlayerRef::You)
    };
    Ok(Expr::TurnHistory(who, h))
}

/// Whether `objects` is `ControlledBy(One(AbilityController))`.
fn yours(objects: &Value) -> bool {
    let one = args(objects);
    kind(objects) == Some("ControlledBy")
        && kind(one) == Some("One")
        && kind(args(one)) == Some("AbilityController")
}
