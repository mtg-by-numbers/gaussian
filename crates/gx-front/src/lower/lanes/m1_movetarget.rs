//! `gx-front::lower::lanes::m1_movetarget`: an optional move of the ability's
//! target, with an effect that follows only if it was done, as a triggered
//! ability resolves (CR 118.1, 601.2c, 608.2c, 608.2d).
//!
//! The release spells it as an optional `PayCost` whose one cost part moves
//! the ability's own target (to its owner's hand or to exile), then `If
//! PaymentChosen` over the rest of the body. That is not a cost: a cost never
//! targets (CR 601.2c), and this one names the target the trigger announced
//! (CR 115.1). The lane reads the exact shape (two instructions, nothing else
//! in the body paying) and lets the shared lowering lower an `Optional` of
//! the plain `Move` followed by the `If`'s own instructions, so the ability
//! lowers to one [`gx_ir::effect::Effect::May`]. Sound because the target is
//! announced as exactly one (an illegal one leaves the ability with no legal
//! target, which does not resolve, CR 608.2b), so the move happens whenever
//! the controller chooses it. A move that a replacement effect changes is not
//! told apart from one that happened (left: the `Left:` of the pull request).
//!
//! Refused by keeping the shared lowering (and its refusal): a payment that is
//! not optional, a target that is not exactly one, a chosen count, a
//! destination other than the hand or exile, any other payer, an `otherwise`
//! branch, and a second payment in the body.

use super::super::{args, kind};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::triggered as shared_triggered;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[];

/// This lane's hooks: a triggered ability that may move its target.
pub const HOOKS: Hooks = Hooks {
    triggered: Some(triggered),
    ..Hooks::NONE
};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn instructions(b: &Value) -> &[Value] {
    field(b, "instructions").arr().unwrap_or(&[])
}

/// Whether `v` holds a node of kind `k` anywhere.
fn holds(v: &Value, k: &str) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(|x| holds(x, k)),
        Value::Obj(m) => kind(v) == Some(k) || m.iter().any(|(_, x)| holds(x, k)),
        _ => false,
    }
}

/// What the lane read: the moved set and destination, the payment's result id
/// and the instructions of the `If`'s `then`.
struct Plan<'a> {
    set: &'a Value,
    destination: &'a Value,
    result: &'a Value,
    then: &'a [Value],
}

/// The set and destination of the one optional move of a `PayCost` `a` whose
/// selection is exactly the one target.
pub(super) fn moved(a: &Value) -> Option<(&Value, &Value)> {
    if kind(field(a, "player")) != Some("AbilityController")
        || !matches!(a.get("optional"), Some(Value::Bool(true)))
    {
        return None;
    }
    let [part] = field(field(a, "cost"), "parts").arr()? else {
        return None;
    };
    let mv = part.get("Move")?;
    let [sel] = field(mv, "selections").arr()? else {
        return None;
    };
    let objects = field(sel, "objects");
    let one_target = kind(objects) == Some("One") && kind(args(objects)) == Some("Target");
    (field(sel, "choose").is_null() && one_target).then(|| (objects, field(mv, "destination")))
}

/// The shape in the body `b` of a triggered ability, if it is exactly one.
fn plan(b: &Value) -> Option<Plan<'_>> {
    let [pay, iff] = instructions(b) else {
        return None;
    };
    if kind(pay) != Some("Effect") || kind(iff) != Some("If") {
        return None;
    }
    let op = field(args(pay), "operation");
    if kind(op) != Some("PayCost") {
        return None;
    }
    let (set, destination) = moved(args(op))?;
    let result = field(args(pay), "result");
    let a = args(iff);
    let cond = field(a, "condition");
    if kind(cond) != Some("PaymentChosen")
        || args(cond) != result
        || !instructions(field(a, "otherwise")).is_empty()
    {
        return None;
    }
    let then = instructions(field(a, "then"));
    (!holds(field(a, "then"), "PayCost") && !holds(field(a, "then"), "PaymentChosen")).then_some(
        Plan {
            set,
            destination,
            result,
            then,
        },
    )
}

fn obj(members: Vec<(&str, Value)>) -> Value {
    Value::Obj(
        members
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect(),
    )
}

/// The ability `x` with the payment and its `If` read as an `Optional` of the
/// plain move and the `If`'s instructions.
fn rewrite(x: &Value, p: &Plan<'_>) -> Value {
    let mv = obj(vec![
        ("kind", Value::Str("Effect".into())),
        (
            "args",
            obj(vec![
                (
                    "operation",
                    obj(vec![
                        ("kind", Value::Str("Move".into())),
                        (
                            "args",
                            obj(vec![
                                ("destination", p.destination.clone()),
                                ("objects", p.set.clone()),
                                ("qualifiers", Value::Arr(Vec::new())),
                            ]),
                        ),
                    ]),
                ),
                ("result", p.result.clone()),
            ]),
        ),
    ]);
    // Wrong lowering (scenario mutant): the effect sits beside the optional
    // move, so declining the move still does it (CR 608.2c).
    let beside = crate::toggle::on("may-move-effect-always");
    let mut body = vec![mv];
    if !beside {
        body.extend(p.then.iter().cloned());
    }
    let optional = obj(vec![
        ("kind", Value::Str("Optional".into())),
        (
            "args",
            obj(vec![
                (
                    "decider",
                    obj(vec![("kind", Value::Str("AbilityController".into()))]),
                ),
                ("body", obj(vec![("instructions", Value::Arr(body))])),
            ]),
        ),
    ]);
    let mut all = vec![optional];
    if beside {
        all.extend(p.then.iter().cloned());
    }
    let new_body = obj(vec![("instructions", Value::Arr(all))]);
    Value::Obj(
        x.obj()
            .unwrap_or(&[])
            .iter()
            .map(|(k, v)| {
                let v = if k == "body" {
                    new_body.clone()
                } else {
                    v.clone()
                };
                (k.clone(), v)
            })
            .collect(),
    )
}

/// The one `Optional` the instructions `ins` are when they are such a payment
/// and its `If` (`super::paid_reads`, whose steps read the object moved).
pub(super) fn optional(ins: &[Value]) -> Option<Vec<Value>> {
    let x = obj(vec![(
        "body",
        obj(vec![("instructions", Value::Arr(ins.to_vec()))]),
    )]);
    let new = rewrite(&x, &plan(field(&x, "body"))?);
    Some(instructions(field(&new, "body")).to_vec())
}

/// A triggered ability that may move its one target: the shared lowering of
/// the rewritten ability.
fn triggered(x: &Value, ev: &Value) -> Answer<gx_ir::ability::Ability> {
    let p = plan(field(x, "body"))?;
    // An "up to" target may be none: the `If` would then still run.
    let targets = field(field(x, "announcement"), "targets").arr()?;
    if targets.is_empty()
        || !targets
            .iter()
            .all(|t| field(t, "count").get("Exactly").is_some())
    {
        return None;
    }
    Some(shared_triggered(&rewrite(x, &p), ev))
}
