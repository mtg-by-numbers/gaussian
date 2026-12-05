//! `gx-front::lower::lanes::m1p_history`: the M1P-5c lane's lowering. "An
//! opponent was dealt N or more damage this turn" (CR 102.2, 120.3a, 500.4):
//! an `ExistsPlayer` over the controller's opponents (`m1_l17::condition`
//! asks [`opponent_history`] when the compared side is an event history)
//! whose condition compares the bound player's total damage taken this turn
//! with a constant lowers to [`Cond::OpponentHistory`]. The history is every
//! damage, from any source, dealt to that player: grouping `SourceRecipient`,
//! kind and source `Any`, measure `TotalAmount`, window `ThisTurn`. Any other
//! measure, window, grouping, kind, source, binding or number refuses by
//! shape.

use super::Hooks;
use crate::json::Value;
use crate::lower::filter::{comparison, number};
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::arith::History;
use gx_ir::flow::Cond;
use gx_ir::value::Value as Num;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["HistoryMeasure::TotalAmount"];

/// This lane's hooks: none; `m1_l17::condition` calls [`opponent_history`].
pub const HOOKS: Hooks = Hooks::NONE;

/// The member `k` of object `v`, null when absent.
fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether member `k` of `v` is the string `want`, else the refusal `why`.
fn is(v: &Value, k: &str, want: &str, why: &str) -> Result<(), Refusal> {
    if at(v, k).str() == Some(want) {
        Ok(())
    } else {
        Err(shape(why))
    }
}

/// The history event: all damage dealt to the player bound by loop `b`.
fn damage(ev: &Value, b: i64) -> Result<(), Refusal> {
    let d = ev.get("Damage").ok_or_else(|| shape("history event"))?;
    is(d, "grouping", "SourceRecipient", "history grouping")?;
    is(d, "kind", "Any", "history event")?;
    is(d, "source_kind", "Any", "history source")?;
    is(d, "subject", "Recipient", "history event")?;
    if kind(at(d, "sources")) != Some("Any") {
        return Err(shape("history source"));
    }
    let one = at(d, "recipients")
        .get("Players")
        .ok_or_else(|| shape("history recipient"))?;
    let bound = kind(one) == Some("One")
        && kind(args(one)) == Some("Bound")
        && args(args(one)).int() == Some(b);
    bound
        .then_some(())
        .ok_or_else(|| shape("history recipient"))
}

/// The condition of an `ExistsPlayer` over the controller's opponents: the
/// bound player `binding`'s damage total this turn against a constant.
pub fn opponent_history(binding: &Value, cond: &Value) -> Result<Cond, Refusal> {
    let b = binding
        .int()
        .ok_or_else(|| shape("exists player binding"))?;
    let a = args(cond);
    let (h, t) = (args(at(a, "left")), at(a, "test"));
    if kind(t) != Some("Compare") {
        return Err(shape("history compare"));
    }
    is(h, "measure", "TotalAmount", "history measure")?;
    is(h, "window", "ThisTurn", "history window")?;
    damage(at(h, "event"), b)?;
    let (op, n) = (args(t).get("comparison"), at(args(t), "value"));
    let op = comparison(op.unwrap_or(&Value::Null))?;
    match number(n)? {
        n @ Num::Fixed(_) => Ok(Cond::OpponentHistory(History::DamageTaken, op, n)),
        _ => Err(shape("history number")),
    }
}
