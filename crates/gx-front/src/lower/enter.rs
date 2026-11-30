//! `gx-front::lower::enter`: the enter lowering family: a permanent's replacement effects on how it enters (CR 614.1c, 614.1d, 614.12).
//!
//! A `Replacement` whose `active` is `SourceEntering`, whose event is
//! `Enter` of the source itself (`SameObject(Source)`), and whose body is
//! only `ModifyEvent` effects that set it tapped or add counters lowers to
//! `Ability::Enter` ([`gx_ir::enter::Entry`]): the permanent's own entry
//! modifiers, a self-replacement (CR 614.12). A counter amount is a
//! constant or the X its spell was cast with (CR 107.3m).
//!
//! A body that is one `If` whose `then` only sets it tapped and that has no
//! `otherwise` ("enters tapped unless you control ...", CR 614.1c, 608.2c)
//! lowers its condition with `flow::condition` into `Entry::tapped_if`; any
//! other `If` refuses `shape:enter condition`.
//!
//! Refused by name: a condition of another shape (`shape:enter condition`), a payment
//! (`shape:enter payment`), a choice (`shape:enter choice`) and any other
//! counter amount (`shape:enter counter amount`). A replacement that is not
//! `SourceEntering` keeps today's `Ability::Replacement` refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, args, flow, kind, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::effect::Counter;
use gx_ir::enter::Entry;
use gx_ir::value::Value as Num;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "Ability::Replacement",
    "ReplacementActive::SourceEntering",
    "ReplacementEvent::Enter",
    "Operation::ModifyEvent",
    "EventChange::SetTapped",
    "EventChange::AddCounters",
    // The X of the spell the permanent was (CR 107.3m); elsewhere still
    // refused by `filter::number` as `Expr::CastX`.
    "Expr::CastX",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "enter/2";

/// The ability a `Replacement` ability's arguments `x` lower to, or `None`
/// for today's `Ability::Replacement` refusal (`super::ability::ability`).
pub fn ability(x: &Value) -> Option<Result<Ability, Refusal>> {
    if x.get("active").and_then(Value::str) != Some("SourceEntering") {
        return None;
    }
    Some(entry(x).map(|e| Ability::Enter(Box::new(e))))
}

/// Whether `ev` is `Enter` of the source itself (CR 614.1c).
fn own_entering(ev: Option<&Value>) -> bool {
    let objects = ev
        .and_then(|e| e.get("Enter"))
        .and_then(|e| e.get("objects"));
    objects.is_some_and(|o| kind(o) == Some("SameObject") && kind(args(o)) == Some("Source"))
}

fn entry(x: &Value) -> Result<Entry, Refusal> {
    if !own_entering(x.get("event")) {
        return Err(shape("enter event"));
    }
    let ins = x
        .get("body")
        .and_then(|b| b.get("instructions"))
        .and_then(Value::arr)
        .unwrap_or(&[]);
    if ins.is_empty() {
        return Err(shape("empty body"));
    }
    if let [i] = ins
        && kind(i) == Some("If")
    {
        return conditional(args(i));
    }
    let mut e = Entry::default();
    body(ins, &mut e)?;
    Ok(e)
}

/// "Enters tapped unless ...": the `If` arguments `a` with a condition, a
/// `then` that only sets it tapped and no `otherwise` (CR 614.1c, 608.2c).
fn conditional(a: &Value) -> Result<Entry, Refusal> {
    let list = |k: &str| {
        a.get(k)
            .and_then(|b| b.get("instructions"))
            .and_then(Value::arr)
            .unwrap_or(&[])
    };
    if !list("otherwise").is_empty() {
        return Err(shape("enter condition"));
    }
    let mut then = Entry::default();
    body(list("then"), &mut then)?;
    if !then.tapped || !then.counters.is_empty() || then.tapped_if.is_some() {
        return Err(shape("enter condition"));
    }
    let c = a.get("condition").ok_or_else(|| shape("enter condition"))?;
    Ok(Entry {
        tapped_if: Some(flow::condition(c)?),
        ..Entry::default()
    })
}

/// The unconditional instructions `ins` into `e`.
fn body(ins: &[Value], e: &mut Entry) -> Result<(), Refusal> {
    for i in ins {
        match kind(i) {
            Some("Effect") => {}
            Some("If") => return Err(shape("enter condition")),
            other => return Err(format!("Instruction::{}", other.unwrap_or("?"))),
        }
        let op = args(i).get("operation").unwrap_or(&Value::Null);
        match kind(op) {
            Some("ModifyEvent") => change(args(op).get("change"), e)?,
            Some("PayCost") => return Err(shape("enter payment")),
            Some("ChooseValue" | "ChooseObjects") => return Err(shape("enter choice")),
            other => return Err(format!("Operation::{}", other.unwrap_or("?"))),
        }
    }
    Ok(())
}

/// One `EventChange` into `e`: tapped (CR 614.1d) or counters (614.1c, 122.6).
fn change(c: Option<&Value>, e: &mut Entry) -> Result<(), Refusal> {
    let c = c.unwrap_or(&Value::Null);
    if let Some(t) = c.get("SetTapped") {
        let tapped = match t {
            Value::Bool(b) => *b,
            _ => t.arr().and_then(|a| a.first()) == Some(&Value::Bool(true)),
        };
        if !tapped {
            return Err(shape("enter untapped"));
        }
        e.tapped = true;
        return Ok(());
    }
    if let Some(a) = c.get("AddCounters") {
        let k = counter(a.get("kind").unwrap_or(&Value::Null))?;
        let n = amount(a.get("amount").unwrap_or(&Value::Null))?;
        e.counters.push((k, n));
        return Ok(());
    }
    let name = match c {
        Value::Obj(m) => m.first().map(|(k, _)| k.as_str()).unwrap_or("?"),
        Value::Str(s) => s.as_str(),
        _ => "?",
    };
    Err(format!("EventChange::{name}"))
}

/// A +1/+1 or -1/-1 counter kind (CR 122.1a), as `PutCounters` reads it.
fn counter(k: &Value) -> Result<Counter, Refusal> {
    match k.get("PowerToughness").and_then(Value::arr) {
        Some([p, t]) if p.int() == Some(1) && t.int() == Some(1) => Ok(Counter::PlusOne),
        Some([p, t]) if p.int() == Some(-1) && t.int() == Some(-1) => Ok(Counter::MinusOne),
        _ => Err("CounterKind::Named".into()),
    }
}

/// A counter amount: a constant from 1 to 255, or the X of the spell the
/// permanent was (`CastX` of the source, CR 107.3m).
fn amount(v: &Value) -> Result<Num, Refusal> {
    match kind(v) {
        Some("Constant") => args(v)
            .int()
            .filter(|n| (1..=255).contains(n))
            .and_then(|n| i32::try_from(n).ok())
            .map(Num::Fixed)
            .ok_or_else(|| shape("enter counter amount")),
        Some("CastX") if kind(args(v)) == Some("Source") => Ok(Num::X),
        _ => Err(shape("enter counter amount")),
    }
}
