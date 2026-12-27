//! `gx-front::lower::counter::cost`: counters put or removed to pay a cost (CR 118.3, 122.6,
//! 602.2b), on the source or on a permanent the payer chooses.

use super::super::{Refusal, args, filter, kind, null, shape};
use super::object_kind;
use crate::json::Value;
use gx_ir::cost::CostPart;
use gx_ir::filter::{ObjRef, ObjSet};
use gx_ir::value::Value as Num;

/// The cost part `op` with arguments `a` is, when it moves counters; `None` for another part
/// and for a shape that keeps the `CostPart::<kind>` refusal.
pub(in crate::lower) fn part(op: &str, a: &Value) -> Option<Result<CostPart, Refusal>> {
    match op {
        "PutCounters" => put_on_source(a),
        "RemoveCounters" => remove_from_source(a),
        _ => None,
    }
}

/// One placement that puts a constant number of counters on the source.
fn put_on_source(a: &Value) -> Option<Result<CostPart, Refusal>> {
    let [p] = a.arr()? else {
        return None;
    };
    if !source_only(p.get("recipients").unwrap_or(&Value::Null)) || !null(p.get("selection")) {
        return None;
    }
    let Ok(kind) = object_kind(p.get("kind").unwrap_or(&Value::Null)) else {
        return None;
    };
    Some(
        constant(p.get("amount").unwrap_or(&Value::Null))
            .map(|count| CostPart::PutCountersOnSource { kind, count }),
    )
}

/// One removal from the source, of one known kind, with an exact constant
/// count.
fn remove_from_source(a: &Value) -> Option<Result<CostPart, Refusal>> {
    let [p] = a.get("removals").and_then(Value::arr)? else {
        return None;
    };
    if !controller_or_null(p.get("player")) {
        return None;
    }
    if !source_only(p.get("recipients").unwrap_or(&Value::Null)) {
        return remove_from_chosen(p);
    }
    if !null(p.get("selection")) {
        return None;
    }
    // `CounterAmount::Count(Count)`, a non-adjacent enum: the count is under
    // its variant name, and the release's exact count is `Exactly(Expr)`
    // (CR 122.1); `AtLeast` and any other count keep the shape refusal.
    let count = p.get("amount").and_then(|v| v.get("Count"))?;
    let count = match count.get("Exactly") {
        Some(c) => c,
        None if kind(count) == Some("Constant") => count,
        None => return Some(Err(shape("counter cost"))),
    };
    // No kind named is "a counter": counters of any kind (CR 122.8).
    let counter = match p.get("kind") {
        None | Some(Value::Null) => None,
        Some(k) => Some(object_kind(k).ok()?),
    };
    Some(constant(count).map(|count| CostPart::RemoveCounters {
        from: ObjRef::Source,
        counter,
        count: Num::Fixed(i32::from(count)),
    }))
}

/// One removal from a permanent its payer chooses (CR 118.3, 602.2b, 122.8):
/// `recipients` are the battlefield permanents passing a filter and
/// `selection` picks exactly one, by the ability's controller. The kind is one
/// counter kind, or none for "a counter".
fn remove_from_chosen(p: &Value) -> Option<Result<CostPart, Refusal>> {
    let recipients = p.get("recipients").unwrap_or(&Value::Null);
    let sel = p.get("selection").filter(|v| !v.is_null())?;
    if kind(recipients) != Some("Objects")
        || !controller_or_null(sel.get("player"))
        || sel
            .get("count")
            .and_then(|c| c.get("Exactly"))
            .is_none_or(|c| kind(c) != Some("Constant") || args(c).int() != Some(1))
    {
        return None;
    }
    let ObjSet::Zone {
        zone: gx_ir::filter::Zone::Battlefield,
        players: None,
        filter: f,
    } = filter::set(args(recipients)).ok()?
    else {
        return None;
    };
    let counter = match p.get("kind") {
        None | Some(Value::Null) => None,
        Some(k) => Some(object_kind(k).ok()?),
    };
    let count = p.get("amount").and_then(|v| v.get("Count"))?;
    let count = count.get("Exactly").unwrap_or(count);
    Some(constant(count).map(|count| CostPart::RemoveCountersFrom {
        filter: f,
        counter,
        count,
    }))
}

/// The removing player: absent, or the ability's controller (CR 122.1: the
/// source is on the battlefield under that player's control); any other player
/// refuses the cost part.
fn controller_or_null(p: Option<&Value>) -> bool {
    let Some(p) = p.filter(|p| !p.is_null()) else {
        return true;
    };
    match kind(p) {
        Some("AbilityController") => true,
        Some("One") => kind(args(p)) == Some("AbilityController"),
        _ => false,
    }
}

/// Whether a `Recipients` names exactly the source.
fn source_only(r: &Value) -> bool {
    kind(r) == Some("Objects")
        && kind(args(r)) == Some("One")
        && kind(args(args(r))) == Some("Source")
}

/// A `Constant` count of 1 to 255.
fn constant(v: &Value) -> Result<u8, Refusal> {
    if kind(v) != Some("Constant") {
        return Err(shape("counter cost"));
    }
    args(v)
        .int()
        .and_then(|n| u8::try_from(n).ok())
        .filter(|&n| n >= 1)
        .ok_or_else(|| shape("counter cost"))
}
