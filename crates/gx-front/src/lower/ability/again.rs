//! `gx-front::lower::ability::again`: a body that is one process a player or the text may have done
//! again (CR 608.2c, 608.2d).
//!
//! | Parser kind | IR |
//! |---|---|
//! | `Repeatable`, the body's one instruction | its own instructions as the body's |
//! | `RepeatableWithLimit { amount }`, the same | the same, `amount` in each `Again` |
//! | `RepeatProcess` in one of them | `Effect::Again`, the last thing its pass does (the compile checks it) |
//!
//! A process that is done again for a payment keeps a refusal by name, and so does one that moves its
//! own target, which the second pass would read as it was before the first (CR 608.2b).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Ability, Effect, Refusal, Value, args, field, kind, number, shape};
use crate::fields;
use crate::lower::lanes::m1_t4::node;
use crate::lower::lanes::m1_thisway::with;

/// An ability whose body is one process, lowered from a copy whose body is the instructions of the
/// process, each `RepeatProcess` with its number; `None` for every other ability.
pub(super) fn ability(a: &Value) -> Option<Result<Ability, Refusal>> {
    let x = args(a);
    if kind(a) == Some("WithPresentation") {
        // The words around an ability say nothing of what it does (CR 207.2).
        return ability(field(x, "ability"));
    }
    let [one] = field(field(x, "body"), "instructions").arr()? else {
        return None;
    };
    let y = args(one);
    let (list, times) = match kind(one)? {
        "Repeatable" => (field(y, "instructions").arr()?, &Value::Null),
        "RepeatableWithLimit" => (
            field(field(y, "body"), "instructions").arr()?,
            field(y, "amount"),
        ),
        _ => return None,
    };
    if list.iter().any(paid_for) {
        return Some(Err(shape("process repeated for a payment")));
    }
    if list.iter().any(moves_target) {
        return Some(Err(shape("process that moves its target")));
    }
    let new: Vec<_> = list.iter().map(|v| counted(v, times)).collect();
    let body = with(field(x, "body"), "instructions", Value::Arr(new.clone()));
    let copy = with(a, "args", with(x, "body", body.clone()));
    let since = fields::mark();
    let r = super::ability(&copy);
    if r.is_ok() {
        for (old, new) in list.iter().zip(&new) {
            fields::read_rewritten(since, old, new);
        }
        fields::read_rewritten(since, a, &copy);
    }
    Some(r)
}

/// `RepeatProcess` of a process of this module.
pub(super) fn effect(a: &Value) -> Result<Effect, Refusal> {
    match a.get("times") {
        None => Err("Operation::RepeatProcess".into()),
        Some(Value::Null) => Ok(Effect::Again(None)),
        Some(n) => Ok(Effect::Again(Some(number(n)?))),
    }
}

fn counted(v: &Value, times: &Value) -> Value {
    match v {
        _ if kind(v) == Some("RepeatProcess") => node(
            "RepeatProcess",
            with(&Value::Obj(Vec::new()), "times", times.clone()),
        ),
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| (k.clone(), counted(x, times)))
                .collect(),
        ),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| counted(x, times)).collect()),
        _ => v.clone(),
    }
}

/// Whether some part of `v`, or `v` itself, passes `test`.
fn has(v: &Value, test: &dyn Fn(&Value) -> bool) -> bool {
    test(v)
        || match v {
            Value::Obj(m) => m.iter().any(|(_, x)| has(x, test)),
            Value::Arr(xs) => xs.iter().any(|x| has(x, test)),
            _ => false,
        }
}

/// Whether the process goes on in `v` only as a cost is paid, or is not.
fn paid_for(v: &Value) -> bool {
    has(v, &|v| {
        kind(v) == Some("If")
            && has(field(args(v), "condition"), &|c| {
                kind(c) == Some("PaymentChosen")
            })
            && has(v, &|x| kind(x) == Some("RepeatProcess"))
    })
}

/// Whether `v` moves an object the ability targets.
fn moves_target(v: &Value) -> bool {
    has(v, &|v| {
        matches!(kind(v), Some("Move" | "Destroy" | "Sacrifice"))
            && has(field(args(v), "objects"), &|o| kind(o) == Some("Target"))
    })
}
