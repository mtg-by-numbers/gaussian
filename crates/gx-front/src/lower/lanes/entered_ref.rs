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
