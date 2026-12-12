//! `gx-front::lower::lanes::pay_by_doing`: "you may [do something]; if you do,
//! [effect]" where the thing done is an action of the controller, not a cost
//! (CR 118.12, 121.3, 608.2c, 608.2d).
//!
//! The release spells it as an optional `PayCost` of the controller with one
//! cost part, a `Draw` or a `PlayerAction`, then an `If` on it with an empty
//! else arm. An action is done, not paid, so the shared lowering refuses both
//! parts. The lane reads the pair in any instruction list and lowers it to one
//! [`Effect::May`] over the action and the `then` arm, as a plain "you may"
//! around both steps does (608.2d): one question, nothing after it on a no
//! (608.2c), a draw from an empty library still chosen (121.3).
//!
//! The action must always happen once chosen: a draw, a gain or loss of life,
//! damage, a token, a counter or a pump of the controller, naming no object but
//! the source. An action on a target, a chosen or observed object or the event's
//! subject may find it gone (118.3) and keeps its refusal, as do a payment that
//! is not optional, another payer or doer, a second cost part, an else arm and
//! a second payment (or a read of one) in the list.

use super::Hooks;
use crate::json::Value;
use crate::lower::ability::instructions;
use crate::lower::{Refusal, args, kind};
use gx_ir::effect::Effect;

/// None: the two cost parts are accepted through [`exempt`], only in a pair
/// this lane lowers.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: the census exemption (`pair` is called from
/// `ability::instructions`).
pub const HOOKS: Hooks = Hooks {
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The operations an action may be: each happens whenever it is chosen.
const ACTIONS: &[&str] = &[
    "Draw",
    "GainLife",
    "LoseLife",
    "DealDamage",
    "CreateTokens",
    "CreateContinuousEffect",
    "PutCounters",
];

/// Nodes naming an object that may be gone when the action happens.
const OBJECTS: &[&str] = &["Target", "Selected", "Observed", "Recorded", "EventSubject"];

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether `v` holds a node of kind `k` anywhere.
fn holds(v: &Value, k: &str) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(|x| holds(x, k)),
        Value::Obj(m) => kind(v) == Some(k) || m.iter().any(|(_, x)| holds(x, k)),
        _ => false,
    }
}

/// An object node from its members.
fn o(members: Vec<(&str, Value)>) -> Value {
    Value::Obj(members.into_iter().map(|(k, v)| (k.into(), v)).collect())
}

/// A `{"kind": k, "args": a}` node, or just `{"kind": k}` for a null `a`.
fn node(k: &str, a: Value) -> Value {
    let kv = ("kind", Value::Str(k.into()));
    o(if a.is_null() { vec![kv] } else { vec![kv, ("args", a)] })
}

fn instrs(b: &Value) -> &[Value] {
    field(b, "instructions").arr().unwrap_or(&[])
}

fn is_you(v: &Value) -> bool {
    kind(v) == Some("AbilityController")
}

/// Whether `v` is the one player, the ability's controller.
fn one_you(v: &Value) -> bool {
    kind(v) == Some("One") && is_you(args(v))
}

/// What the lane read: the action's instructions and the `If`'s `then`.
struct Plan<'a> {
    action: Vec<Value>,
    then: &'a [Value],
}

/// One instruction of an action: an effect of the controller on nothing that
/// may be gone.
fn action_ok(inst: &Value) -> bool {
    if kind(inst) != Some("Effect") {
        return false;
    }
    let op = field(args(inst), "operation");
    let a = args(op);
    kind(op).is_some_and(|k| ACTIONS.contains(&k))
        && a.get("players").is_none_or(one_you)
        && !OBJECTS.iter().any(|k| holds(op, k))
}

/// The action of the optional payment `a`, or `None` when it is not one the
/// lane takes. A `Draw` part is the draw of its count.
fn action(a: &Value) -> Option<Vec<Value>> {
    if !is_you(field(a, "player")) || !matches!(a.get("optional"), Some(Value::Bool(true))) {
        return None;
    }
    let [part] = field(field(a, "cost"), "parts").arr()? else {
        return None;
    };
    if let Some(d) = part.get("Draw") {
        let you = node("One", node("AbilityController", Value::Null));
        let draw = o(vec![("amount", field(d, "count").clone()), ("players", you)]);
        let none = Value::Int(i64::from(u32::MAX));
        let args = o(vec![("operation", node("Draw", draw)), ("result", none)]);
        let eff = node("Effect", args);
        return Some(vec![eff]);
    }
    let pa = part.get("PlayerAction")?;
    if !is_you(field(pa, "player")) {
        return None;
    }
    let body = instrs(field(pa, "body"));
    (!body.is_empty() && body.iter().all(action_ok)).then(|| body.to_vec())
}

/// The pair at `at`, if it is exactly one in `ins`.
fn matched(ins: &[Value], at: usize) -> Option<Plan<'_>> {
    let (pay, iff) = (ins.get(at)?, ins.get(at + 1)?);
    if kind(pay) != Some("Effect") || kind(iff) != Some("If") {
        return None;
    }
    let op = field(args(pay), "operation");
    if kind(op) != Some("PayCost") {
        return None;
    }
    let action = action(args(op))?;
    let result = field(args(pay), "result");
    let a = args(iff);
    let cond = field(a, "condition");
    if kind(cond) != Some("PaymentChosen")
        || args(cond) != result
        || !instrs(field(a, "otherwise")).is_empty()
    {
        return None;
    }
    // One payment in the list: a later `Paid` number counts the payments in
    // order, and this one no longer is.
    let others = ins
        .iter()
        .enumerate()
        .any(|(i, x)| i != at && i != at + 1 && (holds(x, "PayCost") || holds(x, "PaymentChosen")));
    let then = field(a, "then");
    (!others && !holds(then, "PayCost") && !holds(then, "PaymentChosen")).then_some(Plan {
        action,
        then: instrs(then),
    })
}

/// The effects of the pair at `at` in `ins` and the instructions it took, or
/// `None` for any other shape (`ability::instructions`).
pub fn pair(ins: &[Value], at: usize) -> Option<(usize, Result<Vec<Effect>, Refusal>)> {
    let p = matched(ins, at)?;
    // Wrong lowering (scenario mutant): the action is forced, never asked.
    let forced = crate::toggle::on("pay-by-doing-not-asked");
    // Wrong lowering (scenario mutant): the rest happens on a no too.
    let beside = crate::toggle::on("pay-by-doing-rest-unconditional");
    let mut inner = p.action;
    if !beside {
        inner.extend(p.then.iter().cloned());
    }
    let res = if forced {
        instructions(&inner)
    } else {
        instructions(&inner).map(|e| vec![Effect::May(e)])
    };
    let res = res.and_then(|mut e| {
        if beside {
            e.extend(instructions(p.then)?);
        }
        Ok(e)
    });
    Some((2, res))
}

/// The number of pairs this lane takes in `v`.
fn pairs(v: &Value) -> usize {
    match v {
        Value::Arr(xs) => {
            let own = (0..xs.len())
                .filter(|&i| matched(xs, i).is_some())
                .count();
            own + xs.iter().map(pairs).sum::<usize>()
        }
        Value::Obj(m) => m.iter().map(|(_, x)| pairs(x)).sum(),
        _ => 0,
    }
}

/// The two cost parts are lowered only in an ability holding a pair this lane
/// takes; a part left over keeps the shared lowering's refusal.
fn exempt(a: &Value, k: &str) -> bool {
    matches!(k, "CostPart::Draw" | "CostPart::PlayerAction") && pairs(a) > 0
}
