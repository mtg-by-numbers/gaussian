//! `gx-front::lower::lanes::m1_z9`: the M1Z-9 lane's lowering. An optional tap of
//! any number of your untapped permanents as an effect resolves,
//! the number tapped then used by the rest of the body (CR 118.12, 701.26a,
//! 608.2c).
//!
//! The release spells it as an optional `PayCost` whose one cost part taps
//! "any number" of a set, then `If PaymentChosen` over the rest of the
//! body, which opens with `BindValue(b, CountObjects(CostObjects{Resolution,
//! Performed}))` and reads `BoundValue(b)`. The lane works at the
//! `triggered` hook: it reads the exact shape, lets the shared lowering lower
//! a body with the payment read as a plain `SetTapped` of that set and the
//! `If` and the `BindValue` dropped, then turns that one `Tap` into
//! [`Effect::TapAnyNumber`], whose number is bound to register `b`.
//!
//! Dropping `If PaymentChosen` is sound only because a payment of none (the
//! controller taps zero) leaves every instruction under it unobservable: the
//! lane takes only a pump whose power and toughness are `BoundValue(b)` or 0
//! (+0/+0 changes nothing) and damage of `BoundValue(b)` (CR 120.8: an object
//! dealt 0 damage was not dealt damage, so there is no event). Any other
//! instruction under the `If` keeps the shared refusal.
//!
//! The census kinds of the shape (`Count::AnyNumber`, `PaymentRef::Resolution`,
//! `CostObjectView::Performed`) are exempted only inside an ability this lane
//! lowers ([`exempt`]); a `CostObjects` read anywhere else keeps its refusal.

use super::super::{args, kind, shape};
use super::m1_thisway::lowered_trigger_copy;
use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[];

/// This lane's hooks: a triggered ability that taps any number as it
/// resolves, and the census exemption for that one shape.
pub const HOOKS: Hooks = Hooks {
    triggered: Some(triggered),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// What the lane read: where the `PayCost` and its `If` are, the tapped set,
/// the payment's result id, the register bound to the number tapped and the
/// rewritten instructions under the `If`.
struct Plan<'a> {
    at: usize,
    set: &'a Value,
    result: &'a Value,
    bind: u8,
    rest: Vec<Value>,
}

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn instructions(b: &Value) -> &[Value] {
    field(b, "instructions").arr().unwrap_or(&[])
}

/// The set of the one "tap any number" cost part of a `PayCost` `a`.
fn tapped_set(a: &Value) -> Option<&Value> {
    if kind(field(a, "player")) != Some("AbilityController")
        || !matches!(a.get("optional"), Some(Value::Bool(true)))
    {
        return None;
    }
    let [part] = field(field(a, "cost"), "parts").arr()? else {
        return None;
    };
    let tap = part.get("ChangeTapState")?;
    if !matches!(tap.get("tapped"), Some(Value::Bool(true)))
        || !matches!(tap.get("symbol"), Some(Value::Bool(false)))
    {
        return None;
    }
    let [sel] = field(tap, "selections").arr()? else {
        return None;
    };
    (field(sel, "choose").str() == Some("AnyNumber") && kind(field(sel, "objects")) == Some("Zone"))
        .then(|| field(sel, "objects"))
}

/// `BoundValue(b)` as a number.
fn bound(v: &Value, b: u8) -> bool {
    kind(v) == Some("BoundValue") && args(v).int() == Some(i64::from(b))
}

/// A number that is `BoundValue(b)` or the constant 0.
fn bound_or_zero(v: &Value, b: u8) -> bool {
    bound(v, b) || (kind(v) == Some("Constant") && args(v).int() == Some(0))
}

/// Whether instruction `i` is unobservable with a count of zero: a pump of
/// `BoundValue(b)` (or 0) only, or damage of `BoundValue(b)` (CR 120.8).
fn zero_safe(i: &Value, b: u8) -> bool {
    if kind(i) != Some("Effect") {
        return false;
    }
    let op = field(args(i), "operation");
    let a = args(op);
    match kind(op) {
        Some("CreateContinuousEffect") => {
            let changes = field(a, "changes").arr().unwrap_or(&[]);
            !changes.is_empty()
                && changes.iter().all(|c| {
                    kind(c) == Some("Pump")
                        && bound_or_zero(field(args(c), "power"), b)
                        && bound_or_zero(field(args(c), "toughness"), b)
                })
        }
        Some("DealDamage") => bound(field(a, "amount"), b),
        _ => false,
    }
}

/// Whether `v` is `CountObjects(CostObjects { Resolution(result), [0], Before, Performed })`.
fn is_tapped_count(v: &Value, result: &Value) -> bool {
    if kind(v) != Some("CountObjects") {
        return false;
    }
    let set = args(v);
    let c = args(set);
    kind(set) == Some("CostObjects")
        && field(c, "component")
            .arr()
            .is_some_and(|v| v.len() == 1 && v[0].int() == Some(0))
        && field(field(c, "payment"), "Resolution") == result
        && field(c, "phase").str() == Some("Before")
        && field(c, "view").str() == Some("Performed")
}

/// The `BindValue` of the count of the permanents the payment tapped.
fn bound_count(i: &Value, result: &Value) -> Option<u8> {
    if kind(i) != Some("Effect") {
        return None;
    }
    let op = field(args(i), "operation");
    if kind(op) != Some("BindValue") {
        return None;
    }
    is_tapped_count(field(args(op), "value"), result)
        .then(|| field(args(i), "result").int())
        .flatten()
        .and_then(|n| u8::try_from(n).ok())
}

/// Replaces every [`is_tapped_count`] in `v` with `BoundValue(bind)`, counting hits.
fn swap_tapped_count(v: &Value, result: &Value, bind: u8, hits: &mut usize) -> Value {
    if is_tapped_count(v, result) {
        *hits += 1;
        return Value::Obj(vec![
            ("kind".into(), Value::Str("BoundValue".into())),
            ("args".into(), Value::Int(i64::from(bind))),
        ]);
    }
    match v {
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| swap_tapped_count(x, result, bind, hits)).collect()),
        Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), swap_tapped_count(x, result, bind, hits))).collect()),
        _ => v.clone(),
    }
}

/// First register `0..=255` not named by any `BoundValue` or `BindValue` in `v`.
fn fresh_bind(v: &Value) -> Option<u8> {
    fn collect(v: &Value, used: &mut [bool; 256]) {
        let id = match kind(v) {
            Some("BoundValue") => args(v).int(),
            Some("Effect") if kind(field(args(v), "operation")) == Some("BindValue") => {
                field(args(v), "result").int()
            }
            _ => None,
        };
        if let Some(b) = id.and_then(|n| u8::try_from(n).ok()) {
            used[usize::from(b)] = true;
        }
        match v {
            Value::Arr(xs) => xs.iter().for_each(|x| collect(x, used)),
            Value::Obj(m) => m.iter().for_each(|(_, x)| collect(x, used)),
            _ => {}
        }
    }
    let mut used = [false; 256];
    collect(v, &mut used);
    used.iter().position(|u| !*u).map(|i| i as u8)
}

/// The shape in the body `b` of a triggered ability, if it is exactly one.
fn plan(b: &Value) -> Option<Plan<'_>> {
    let ins = instructions(b);
    let at = ins.iter().position(|i| {
        kind(i) == Some("Effect")
            && kind(field(args(i), "operation")) == Some("PayCost")
            && tapped_set(args(field(args(i), "operation"))).is_some()
    })?;
    let pay = &ins[at];
    let set = tapped_set(args(field(args(pay), "operation")))?;
    let result = field(args(pay), "result");
    let iff = ins.get(at + 1)?;
    if kind(iff) != Some("If") {
        return None;
    }
    let a = args(iff);
    let cond = field(a, "condition");
    if kind(cond) != Some("PaymentChosen")
        || args(cond) != result
        || !instructions(field(a, "otherwise")).is_empty()
    {
        return None;
    }
    let then = instructions(field(a, "then"));
    let (first, tail) = then.split_first()?;
    let (bind, rest) = if let Some(bind) = bound_count(first, result) {
        (bind, tail.to_vec())
    } else {
        let bind = fresh_bind(b)?;
        let mut hits = 0;
        let rewritten: Vec<Value> = then
            .iter()
            .map(|i| swap_tapped_count(i, result, bind, &mut hits))
            .collect();
        if hits == 0 {
            return None;
        }
        (bind, rewritten)
    };
    (!rest.is_empty() && rest.iter().all(|i| zero_safe(i, bind))).then_some(Plan {
        at,
        set,
        result,
        bind,
        rest,
    })
}

/// The arguments of triggered ability `a` (a presentation wrapper aside).
fn trigger_args(a: &Value) -> Option<&Value> {
    match kind(a) {
        Some("WithPresentation") => trigger_args(field(args(a), "ability")),
        Some("Triggered") => Some(args(a)),
        _ => None,
    }
}

/// Exempt the shape's own kinds inside the one ability that carries it.
fn exempt(a: &Value, k: &str) -> bool {
    matches!(
        k,
        "Count::AnyNumber" | "PaymentRef::Resolution" | "CostObjectView::Performed"
    ) && trigger_args(a).is_some_and(|x| plan(field(x, "body")).is_some())
}

/// The ability `x` with the shape's instructions read as a plain tap of the
/// set, the `If` and the `BindValue` gone and the rest of the body in place.
fn rewrite(x: &Value, p: &Plan<'_>) -> Value {
    let body = field(x, "body");
    let ins = instructions(body);
    let tap = Value::Obj(vec![
        ("kind".into(), Value::Str("Effect".into())),
        (
            "args".into(),
            Value::Obj(vec![
                (
                    "operation".into(),
                    Value::Obj(vec![
                        ("kind".into(), Value::Str("SetTapped".into())),
                        (
                            "args".into(),
                            Value::Obj(vec![
                                ("objects".into(), p.set.clone()),
                                ("tapped".into(), Value::Bool(true)),
                            ]),
                        ),
                    ]),
                ),
                ("result".into(), p.result.clone()),
            ]),
        ),
    ]);
    let mut out: Vec<Value> = ins.get(..p.at).unwrap_or(&[]).to_vec();
    out.push(tap);
    out.extend(p.rest.iter().cloned());
    out.extend(ins.get(p.at + 2..).unwrap_or(&[]).iter().cloned());
    let new_body = Value::Obj(vec![("instructions".into(), Value::Arr(out))]);
    Value::Obj(
        x.obj()
            .unwrap_or(&[])
            .iter()
            .map(|(k, v)| {
                if k == "body" {
                    (k.clone(), new_body.clone())
                } else {
                    (k.clone(), v.clone())
                }
            })
            .collect(),
    )
}

/// The number of `SetTapped` operations anywhere in `v`.
fn taps(v: &Value) -> usize {
    match v {
        Value::Arr(xs) => xs.iter().map(taps).sum(),
        Value::Obj(m) => {
            usize::from(kind(v) == Some("SetTapped"))
                + m.iter().map(|(_, x)| taps(x)).sum::<usize>()
        }
        _ => 0,
    }
}

/// A triggered ability that taps any number as it resolves: the shared
/// lowering of the rewritten ability, its one `Tap` turned into
/// [`Effect::TapAnyNumber`].
fn triggered(x: &Value, ev: &Value) -> Answer<Ability> {
    let p = plan(field(x, "body"))?;
    if taps(field(x, "body")) != 0 {
        return Some(Err(shape("tap any number beside another tap")));
    }
    let bind = p.bind;
    let x2 = rewrite(x, &p);
    let since = crate::fields::mark();
    let res = lowered_trigger_copy(x, &x2, ev);
    if res.is_ok() {
        let orig_then = instructions(field(args(&instructions(field(x, "body"))[p.at + 1]), "then"));
        let new_ins = instructions(field(&x2, "body"));
        let skip = orig_then.len().saturating_sub(p.rest.len());
        for (o, c) in orig_then[skip..].iter().zip(&new_ins[p.at + 1..]) {
            crate::fields::read_rewritten(since, o, c);
        }
    }
    Some(res.and_then(|a| match a {
        Ability::Triggered { event, mut body } => {
            let mut turned = 0;
            for e in &mut body.effects {
                if let Effect::Tap(set) = e {
                    *e = Effect::TapAnyNumber {
                        set: set.clone(),
                        bind,
                    };
                    turned += 1;
                }
            }
            if turned == 1 {
                Ok(Ability::Triggered { event, body })
            } else {
                Err(shape("tap any number"))
            }
        }
        _ => Err(shape("tap any number outside a trigger")),
    }))
}
