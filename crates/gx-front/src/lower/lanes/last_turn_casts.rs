//! `gx-front::lower::lanes::last_turn_casts`: how many spells were cast in the
//! turn before this one (CR 603.4, 601.2i, 500.1). Exactly two intervening ifs
//! lower, each to a test of [`Expr::SpellsLastTurnMax`], the most spells any
//! one player cast last turn (countered spells count, copies do not, CR 707.12;
//! 0 on the first turn):
//!
//! | Oracle shape | IR |
//! |---|---|
//! | the count of every player's casts, window `LastTurn`, equal to 0 (no spell cast in the turn before) | `Compare(SpellsLastTurnMax, Eq, 0)` |
//! | `ExistsPlayer` over every player: that player's casts, window `LastTurn`, 2 or more | `Compare(SpellsLastTurnMax, Ge, 2)` |
//!
//! Any other bound, comparison, measure, player, spell filter or window refuses
//! by shape. `compare_cond` and `m1_l17::condition` call this lane; it answers
//! no hook of its own.

use super::Hooks;
use super::m1p_history::{at, is};
use crate::json::Value;
use crate::lower::filter::{comparison, number};
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::arith::Expr;
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// The parser kinds this lane lowers.
pub const KINDS: &[&str] = &["HistoryWindow::LastTurn"];

/// No hook of its own.
pub const HOOKS: Hooks = Hooks::NONE;

/// `h` is an `EventHistory` count over `LastTurn`.
fn is_last_turn(v: &Value) -> bool {
    kind(v) == Some("EventHistory") && at(args(v), "window").str() == Some("LastTurn")
}

/// The spell-cast event of history `h`, its players as `who` accepts: any
/// spell, counted as occurrences.
fn casts(h: &Value, who: impl Fn(&Value) -> bool) -> Result<(), Refusal> {
    is(h, "measure", "Occurrences", "history measure")?;
    is(h, "window", "LastTurn", "history window")?;
    let s = at(h, "event")
        .get("Spell")
        .ok_or_else(|| shape("history event"))?;
    is(s, "event", "Cast", "history event")?;
    if !who(at(s, "players")) {
        return Err(shape("history players"));
    }
    if kind(at(s, "spells")) != Some("Any") {
        return Err(shape("history spell filter"));
    }
    Ok(())
}

/// The comparison and constant of `Compare` test `t`.
fn bound(t: &Value) -> Result<(Cmp, Num), Refusal> {
    if kind(t) != Some("Compare") {
        return Err(shape("history compare"));
    }
    Ok((
        comparison(at(args(t), "comparison"))?,
        number(at(args(t), "value"))?,
    ))
}

/// The test of the most spells any player cast last turn.
fn max_cast(op: Cmp, n: i32) -> Cond {
    Cond::Compare(
        Num::Expr(Box::new(Expr::SpellsLastTurnMax)),
        op,
        Num::Fixed(n),
    )
}

/// The no-spell-last-turn test: `left` is every player's casts last
/// turn, `t` the comparison with 0. `None` when `left` is no such count.
pub fn none_cast(left: &Value, t: &Value) -> Option<Result<Cond, Refusal>> {
    if !is_last_turn(left) {
        return None;
    }
    Some(casts(args(left), |p| kind(p) == Some("All")).and_then(|()| match bound(t)? {
        (Cmp::Eq, Num::Fixed(0)) => Ok(max_cast(Cmp::Eq, 0)),
        _ => Err(shape("history count")),
    }))
}

/// The some-player-cast-two-or-more test: the `ExistsPlayer`
/// over every player with `binding` `b` and `cond` the bound player's count.
pub fn some_cast(b: i64, cond: &Value) -> Result<Cond, Refusal> {
    if kind(cond) != Some("Compare") {
        return Err(shape("history compare"));
    }
    let a = args(cond);
    let left = at(a, "left");
    if !is_last_turn(left) {
        return Err(shape("history window"));
    }
    casts(args(left), |p| {
        kind(p) == Some("One") && kind(args(p)) == Some("Bound") && args(args(p)).int() == Some(b)
    })?;
    match bound(at(a, "test"))? {
        (Cmp::Ge, Num::Fixed(2)) | (Cmp::Gt, Num::Fixed(1)) => Ok(max_cast(Cmp::Ge, 2)),
        _ => Err(shape("history count")),
    }
}

/// Whether `cond` is a last-turn count of one bound player's casts.
pub fn is_exists_form(cond: &Value) -> bool {
    kind(cond) == Some("Compare") && is_last_turn(at(args(cond), "left"))
}
