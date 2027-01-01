//! `gx-front::lower::counter::cost`: counters put or removed to pay a cost (CR 118.3, 122.6,
//! 602.2b), on the source or on a permanent the payer chooses.

use super::super::{Refusal, args, filter, kind, null, shape};
use super::object_kind;
use crate::json::Value;
use crate::lower::ability::costs::own_number;
use crate::lower::lanes::paid_cast::{ALL, ANY_NUMBER};
use gx_ir::cost::{CostPart, Many};
use gx_ir::filter::{ObjRef, ObjSet};
use gx_ir::value::Value as Num;

/// The cost part `op` with arguments `a` is, when it moves counters; `None` for another part
/// and for a shape that keeps the `CostPart::<kind>` refusal.
pub(in crate::lower) fn part(op: &str, a: &Value) -> Option<Result<CostPart, Refusal>> {
    match op {
        "PutCounters" => put(a),
        "RemoveCounters" => remove_from_source(a),
        _ => None,
    }
}

/// One placement that puts a constant number of counters on the source, on one permanent the
/// payer chooses ([`chosen`]), or on the payer.
fn put(a: &Value) -> Option<Result<CostPart, Refusal>> {
    let [p] = a.arr()? else {
        return None;
    };
    let count = constant(p.get("amount").unwrap_or(&Value::Null));
    if payer_only(p.get("recipients").unwrap_or(&Value::Null)) && null(p.get("selection")) {
        let counter = super::kind(p.get("kind").unwrap_or(&Value::Null)).ok()?;
        let get = |count| CostPart::GetCounters { counter, count };
        return counter.on_player().then(|| count.map(get));
    }
    let kind = object_kind(p.get("kind").unwrap_or(&Value::Null)).ok()?;
    if source_only(p.get("recipients").unwrap_or(&Value::Null)) && null(p.get("selection")) {
        return Some(count.map(|count| CostPart::PutCountersOnSource { kind, count }));
    }
    let filter = chosen(p)?;
    Some(count.map(|count| CostPart::PutCountersOn {
        filter,
        counter: kind,
        count,
    }))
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
    let recipients = p.get("recipients").unwrap_or(&Value::Null);
    let among = p.get("amount").and_then(|v| v.get("AmongThem"));
    let source = source_only(recipients);
    if !source && among.is_none() {
        return remove_from_chosen(p);
    }
    if !null(p.get("selection")) || kind(recipients) != Some("Objects") {
        return None;
    }
    // `CounterAmount::Count(Count)`, a non-adjacent enum: the count is under
    // its variant name, and the release's exact count is `Exactly(Expr)`
    // (CR 122.1). `AmongThem(Count)` is a total over the recipients.
    let amount = p.get("amount")?;
    let all = amount.str() == Some(ALL);
    let count = among
        .or_else(|| amount.get("Count"))
        .or(all.then_some(amount))?;
    // No kind named is "a counter": counters of any kind (CR 122.8).
    let counter = match p.get("kind") {
        None | Some(Value::Null) => None,
        Some(k) => Some(object_kind(k).ok()?),
    };
    let from = if source {
        ObjSet::One(ObjRef::Source)
    } else {
        filter::set(args(recipients)).ok()?
    };
    Some(counted(count, |n| CostPart::RemoveCounters {
        from,
        counter,
        count: Num::Fixed(i32::from(n)),
    }))
}

/// `part` of the count `v`: a constant one, or one counter as many times as the number announced
/// (CR 107.3a, 601.2b); any other count refuses.
fn counted(v: &Value, part: impl FnOnce(u8) -> CostPart) -> Result<CostPart, Refusal> {
    if v.str() == Some(ANY_NUMBER) {
        return own_number(0, part(1));
    }
    if v.str() == Some(ALL) {
        return Ok(CostPart::Announced {
            many: Many::All,
            part: Box::new(part(1)),
        });
    }
    let n = v.get("Exactly").unwrap_or(v);
    if kind(n) == Some("AnnouncedX") {
        return Ok(CostPart::times_x(part(1)));
    }
    if let Some(least) = v.get("AtLeast") {
        return own_number(constant(least)?, part(1));
    }
    constant(n).map(part)
}

/// What the one permanent has to be whose counters pay (CR 118.3, 602.2b): `recipients` are the
/// battlefield permanents passing a filter and `selection` picks exactly one, by the ability's
/// controller.
fn chosen(p: &Value) -> Option<gx_ir::filter::Filter> {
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
    Some(f)
}

/// One removal from a permanent its payer chooses (CR 122.1, [`chosen`]). The kind is one counter
/// kind, or none for "a counter".
fn remove_from_chosen(p: &Value) -> Option<Result<CostPart, Refusal>> {
    let f = chosen(p)?;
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

/// Whether a `Recipients` names exactly the player who pays for a ward (CR 702.21a).
fn payer_only(r: &Value) -> bool {
    kind(r) == Some("Players")
        && kind(args(r)) == Some("One")
        && kind(args(args(r))) == Some("WardPayer")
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
