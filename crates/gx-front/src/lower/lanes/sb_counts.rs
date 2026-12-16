//! `gx-front::lower::lanes::sb_counts`: the number of counters on one object
//! as a number, and doubling them (single-blocker run 12).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `CountCounters { kind, recipients: Objects(One(o)), information: CurrentOrLastKnown }` | `Expr::CountersOn(kind, o)`; a `null` kind is every kind (`None`) | 122.1, 608.2h |
//! | `DoubleCounters { kind, objects: One(o) }` | `AddCounters { on: One(o), counter: kind, count: CountersOn(Some(kind), o) }` | 701.10e |
//! | `DoubleCounters { kind, objects: a set }` | `CountersWhole(on, kind, false)` | 701.10e |
//! | `DoubleCounters { kind: null, objects }` | `CountersWhole(on, EachKind, false)` | 701.10e |
//!
//! A count over a set of objects refuses `shape:counted counters' object`;
//! any other `information` refuses `shape:counter information`. Doubling every
//! kind of counter at once is `Counter::EachKind` (the engine reads each kind's own
//! number); the counters of one kind on each object of a set are `Effect::CountersWhole(_, _, false)` (CR 701.10e).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{Refusal, args, counter, filter, kind, shape};
use gx_ir::arith::Expr;
use gx_ir::effect::{Counter, Effect};
use gx_ir::filter::{ObjRef, ObjSet};
use gx_ir::value::Value as Num;

/// The parser kinds this lane lowers (joined to `lower::lowered`);
/// `Expr::CountCounters` is already the cost-reduction family's.
pub const KINDS: &[&str] = &["Operation::DoubleCounters"];

/// This lane's hooks: a counted number and a doubling.
pub const HOOKS: Hooks = Hooks {
    number: Some(number),
    effect: Some(effect),
    ..Hooks::NONE
};

/// `CountCounters` as [`Expr::CountersOn`]; player recipients fall through to
/// `arith::number` (`Expr::PlayerCounters`, CR 122.1f).
fn number(v: &Value) -> Answer<Num> {
    if kind(v) != Some("CountCounters") {
        return None;
    }
    let a = args(v);
    if kind(a.get("recipients").unwrap_or(&Value::Null)) == Some("Players") {
        return None;
    }
    Some(counted(a).map(|(k, o)| Num::Expr(Box::new(Expr::CountersOn(k, o)))))
}

/// The kind (`None`: every kind) and the object of a `CountCounters`.
fn counted(a: &Value) -> Result<(Option<Counter>, ObjRef), Refusal> {
    if a.get("information").and_then(Value::str) != Some("CurrentOrLastKnown") {
        return Err(shape("counter information"));
    }
    let k = match a.get("kind").unwrap_or(&Value::Null) {
        Value::Null => None,
        k => Some(counter::object_kind(k)?),
    };
    let rec = a.get("recipients").unwrap_or(&Value::Null);
    if kind(rec) != Some("Objects") {
        return Err(shape("counted counters' object"));
    }
    match filter::set(args(rec))? {
        ObjSet::One(o) => Ok((k, o)),
        _ => Err(shape("counted counters' object")),
    }
}

/// `DoubleCounters` of one kind on one object or each of a set: as many again (CR 701.10e).
fn effect(op: &str, a: &Value) -> Answer<Effect> {
    if op != "DoubleCounters" {
        return None;
    }
    Some((|| {
        let k = match a.get("kind").unwrap_or(&Value::Null) {
            // Each kind the object holds, by its own number (CR 701.10e).
            Value::Null => {
                let on = filter::set(a.get("objects").unwrap_or(&Value::Null))?;
                return Ok(Effect::CountersWhole(on, Counter::EachKind, false));
            }
            k => counter::object_kind(k)?,
        };
        let o = match filter::set(a.get("objects").unwrap_or(&Value::Null))? {
            ObjSet::One(o) => o,
            // Each object of a set doubles its own (CR 701.10e).
            on => {
                return Ok(Effect::CountersWhole(on, k, false));
            }
        };
        Ok(Effect::AddCounters {
            on: ObjSet::One(o),
            counter: k,
            count: Num::Expr(Box::new(Expr::CountersOn(Some(k), o))),
        })
    })())
}
