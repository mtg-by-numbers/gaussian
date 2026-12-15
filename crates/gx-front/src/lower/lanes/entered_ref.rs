//! `gx-front::lower::lanes::entered_ref`: the objects a move put onto the
//! battlefield, named by a continuous effect that follows it ("they're black
//! Zombies in addition to their other colors and types").
//!
//! | Instructions | Lowers to |
//! |---|---|
//! | `Transition { phase: After, result: r }` over a `Move` of a zone set onto the battlefield, the affected set of a `CreateContinuousEffect` | `ObjSet::Created(i)`, `i` the mover's effect index: the objects it put onto the battlefield | 608.2c, 611.2c, 400.7 |
//!
//! `m1_thisway` asks [`run`] while it resolves a node and [`moved`] when it
//! reads one back; any other read of such a move keeps its refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::Hooks;
use super::m1_thisway::{EFFECT, Swap, index, with};
use crate::json::Value;
use crate::lower::ability::instructions;
use crate::lower::{args, kind, shape, Refusal};
use gx_ir::filter::ObjSet;

/// The parser kinds this lane lowers: none, it only marks nodes for `m1_thisway`.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: none.
pub const HOOKS: Hooks = Hooks::NONE;

/// The member of a resolved `Transition` whose mover put its objects onto the
/// battlefield: the set is the objects that arrived, read as `ObjSet::Created`.
const ENTERED: &str = "entered";

/// The set a resolved `Transition` names: the arrivals when [`run`] marked it.
pub(super) fn moved(v: &Value) -> Result<ObjSet, Refusal> {
    let i = index(v)?;
    Ok(if v.get(ENTERED).is_some() { ObjSet::Created(i) } else { ObjSet::Moved(i) })
}

/// `n` when it is `Transition { phase: After, result: r }` read by a
/// `CreateContinuousEffect` and `r` names an earlier `Move` of a zone set onto
/// the battlefield that lowers to one effect: the node marked with that
/// effect's index and [`ENTERED`] (CR 608.2c, 611.2c, 400.7). Any other read of
/// such a move keeps its refusal.
pub(super) fn run(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    // The arrivals still on the battlefield: the same objects, read where they
    // are (CR 400.7).
    if kind(n) == Some("InZone") && args(n).get("zone").and_then(Value::str) == Some("Battlefield") {
        let t = args(n).get("objects").unwrap_or(&Value::Null);
        return Ok(transition(ins, j, t)?
            .map(|m| with(n, "args", with(args(n), "objects", m))));
    }
    transition(ins, j, n)
}

/// Whether `v` is `InZone { zone: Battlefield, objects }` over a `Transition`
/// [`run`] marked.
pub(super) fn marked_in_zone(v: &Value) -> bool {
    let a = args(v);
    a.get("zone").and_then(Value::str) == Some("Battlefield")
        && a.get("objects").is_some_and(|t| t.get(ENTERED).is_some() && t.get(EFFECT).is_some())
}

fn transition(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    let op_j = args(&ins[j]).get("operation").unwrap_or(&Value::Null);
    if kind(n) != Some("Transition")
        || n.get(EFFECT).is_some()
        || kind(op_j) != Some("CreateContinuousEffect")
        || args(n).get("phase").and_then(Value::str) != Some("After")
    {
        return Ok(None);
    }
    let Some(r) = args(n).get("result").and_then(Value::int) else {
        return Ok(None);
    };
    let Some(i) = ins[..j].iter().position(|x| {
        kind(x) == Some("Effect") && args(x).get("result").and_then(Value::int) == Some(r)
    }) else {
        return Ok(None);
    };
    let op = args(&ins[i]).get("operation").unwrap_or(&Value::Null);
    let o = args(op);
    // A look chain whose take enters with counters is one effect that
    // answers for its `Move`'s result (CR 122.6, 701.20a).
    if kind(op) == Some("GxLookArrange") && o.get("counter").is_some() {
        let idx = i64::try_from(instructions(&ins[..i])?.len()).map_err(|_| shape("this way source"))?;
        return Ok(Some(with(&with(n, EFFECT, Value::Int(idx)), ENTERED, Value::Bool(true))));
    }
    if kind(op) != Some("Move")
        || kind(o.get("objects").unwrap_or(&Value::Null)) != Some("Zone")
        || o.get("destination").and_then(|d| d.get("Battlefield")).is_none()
    {
        return Ok(None);
    }
    let before = instructions(&ins[..i])?.len();
    if instructions(&ins[..=i])?.len() != before + 1 {
        return Ok(None);
    }
    let idx = i64::try_from(before).map_err(|_| shape("this way source"))?;
    Ok(Some(with(&with(n, EFFECT, Value::Int(idx)), ENTERED, Value::Bool(true))))
}
