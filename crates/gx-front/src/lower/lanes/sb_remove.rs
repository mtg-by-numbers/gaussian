//! `gx-front::lower::lanes::sb_remove`: removing counters of one kind as an
//! effect (single-blocker run 13).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `RemoveCounters { removals: [{ kind, amount: Count(Exactly(n)), recipients: Objects(s), selection: null }] }` | `Effect::RemoveCounters(s, kind, n)` | 122.1, 122.8 |
//! | the same with `amount: All` on one object `o` | `count: CountersOn(Some(kind), o)` | 122.1 |
//! | the same with `amount: All` on a set | `Effect::CountersWhole(on, kind, true)` | 122.1 |
//! | the same with `amount: All` and `kind: null` | `Effect::CountersWhole(on, EachKind, true)` | 122.1, 122.8 |
//!
//! Every other shape keeps a refusal by name: more than one removal
//! (`shape:counter removals`), a removal the player selects ("remove up to
//! three counters", `shape:counter removal selection`), no kind ("a counter
//! of any kind", `shape:counter removal kind`), any other amount
//! (`shape:counter removal amount`) and a remover other than the ability's
//! controller (`shape:counter remover`).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{Refusal, args, counter, filter, kind, shape};
use gx_ir::arith::Expr;
use gx_ir::effect::{Counter, Effect};
use gx_ir::filter::ObjSet;
use gx_ir::value::Value as Num;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["Operation::RemoveCounters", "CounterAmount::All"];

/// This lane's hooks: the effect.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    ..Hooks::NONE
};

/// `RemoveCounters` of one kind from a set (CR 122.1).
fn effect(op: &str, a: &Value) -> Answer<Effect> {
    (op == "RemoveCounters").then(|| removal(a))
}

/// The one removal of a `RemoveCounters`.
fn removal(a: &Value) -> Result<Effect, Refusal> {
    let [r] = a.get("removals").and_then(Value::arr).unwrap_or(&[]) else {
        return Err(shape("counter removals"));
    };
    if !matches!(r.get("selection"), None | Some(Value::Null)) {
        return Err(shape("counter removal selection"));
    }
    let player = r.get("player").unwrap_or(&Value::Null);
    if kind(player) != Some("AbilityController") {
        return Err(shape("counter remover"));
    }
    let rec = r.get("recipients").unwrap_or(&Value::Null);
    if kind(rec) != Some("Objects") {
        return Err(shape("counter removal recipients"));
    }
    let on = filter::set(args(rec))?;
    let amount = r.get("amount").unwrap_or(&Value::Null);
    let k = match r.get("kind").unwrap_or(&Value::Null) {
        // "Remove all counters from it": every kind, each by its own number (CR 122.1).
        Value::Null if matches!(amount, Value::Str(s) if s == "All") => {
            return Ok(Effect::CountersWhole(on, Counter::EachKind, true));
        }
        Value::Null => return Err(shape("counter removal kind")),
        k => counter::object_kind(k)?,
    };
    let count = match (amount, &on) {
        (Value::Str(s), ObjSet::One(o)) if s == "All" => {
            Num::Expr(Box::new(Expr::CountersOn(Some(k), *o)))
        }
        // Each object of a set loses every counter of the kind it has (CR 122.1).
        (Value::Str(s), _) if s == "All" => {
            return Ok(Effect::CountersWhole(on, k, true));
        }
        _ => match amount.get("Count").and_then(|c| c.get("Exactly")) {
            Some(n) => filter::number(n)?,
            None => return Err(shape("counter removal amount")),
        },
    };
    Ok(Effect::RemoveCounters(on, k, count))
}
