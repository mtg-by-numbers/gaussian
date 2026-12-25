//! `gx-front::lower::lanes::paid_reads_put`: a payment that is a card of the
//! controller's hand put onto the battlefield, whose later steps read the
//! permanent (CR 118.12, 608.2c, 608.2d, 400.7).
//!
//! The release spells the offer as an optional `PayCost` of a `Move`. In the
//! copy it is the choice of up to one card and the `Move` of it, which
//! [`super::m1_t15`] lowers to one pick list with a decline
//! (`Effect::PutFromHand`, `Effect::PutAttacking`). "If you do" asks whether
//! that made an object, and each read of what was paid is that object,
//! `ObjRef::Returned(0)`. A body that returns another object to the
//! battlefield is not taken: the two would share that count.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::Hooks;
use super::m1_l19::RETURNED;
use super::m1_thisway::with;
use super::paid_reads::{Took, node, obj, reads, set};
use super::pay_by_doing::field;
use crate::json::Value;
use crate::lower::{args, kind};

/// None: `paid_reads` calls this lane's rewrite.
pub const KINDS: &[&str] = &[];

/// None, as for [`KINDS`].
pub const HOOKS: Hooks = Hooks::NONE;

/// The choice's own result id, above any the release gives a body.
const CHOICE: i64 = 1 << 20;

/// `ins` with the payment at `i` as the choice and the put, and the steps after
/// it reading the permanent; `None` when it is no such payment.
pub(super) fn rewrite(ins: &[Value], i: usize) -> Option<Vec<Value>> {
    let (r, choice, put) = payment(&ins[i])?;
    let others = |x: &Value| super::m1_l19_made::return_result(x).is_some();
    let rest = &ins[i + 1..];
    if !rest.iter().any(reads) || ins.iter().any(|x| any(x, &others)) {
        return None;
    }
    let mut out = ins[..i].to_vec();
    out.extend([choice, put]);
    out.extend(rest.iter().map(|x| object(x, r)));
    Some(out)
}

/// Whether `f` holds of `v` or of an instruction in it, a delayed trigger's own
/// body aside (it counts its returns from 0).
fn any(v: &Value, f: &dyn Fn(&Value) -> bool) -> bool {
    f(v) || match v {
        Value::Arr(xs) => xs.iter().any(|x| any(x, f)),
        Value::Obj(_) if kind(v) == Some("CreateDelayedTrigger") => false,
        Value::Obj(m) => m.iter().any(|(_, x)| any(x, f)),
        _ => false,
    }
}

/// The payment's result id, the choice of one card or none and the put.
fn payment(inst: &Value) -> Option<(i64, Value, Value)> {
    let op = field(args(inst), "operation");
    let a = args(op);
    if kind(inst) != Some("Effect")
        || kind(op) != Some("PayCost")
        || kind(field(a, "player")) != Some("AbilityController")
        || field(a, "optional") != &Value::Bool(true)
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
    let dest = field(mv, "destination");
    let one = field(sel, "choose").get("Exactly")?;
    let cards = field(sel, "objects");
    let scope = field(field(args(cards), "scope"), "Players");
    if dest.get("Battlefield").is_none()
        || kind(one) != Some("Constant")
        || args(one).int() != Some(1)
        || kind(cards) != Some("Zone")
        || field(scope, "zone").str() != Some("Hand")
    {
        return None;
    }
    let r = field(args(inst), "result").int()?;
    let choose = node(
        "ChooseObjects",
        obj(vec![
            ("constraints", Value::Arr(Vec::new())),
            ("count", obj(vec![("AsManyAsCan", one.clone())])),
            ("objects", cards.clone()),
            ("player", field(a, "player").clone()),
        ]),
    );
    let put = node(
        "Move",
        obj(vec![
            ("destination", dest.clone()),
            ("objects", node("Selected", Value::Int(CHOICE))),
            ("qualifiers", Value::Arr(Vec::new())),
        ]),
    );
    let step = |op: Value, id: i64| {
        let a = with(args(inst), "operation", op);
        with(inst, "args", with(&a, "result", Value::Int(id)))
    };
    Some((r, step(choose, CHOICE), step(put, r)))
}

/// The permanent the put `r` made (CR 400.7), `ObjRef::Returned(0)`.
fn made(r: i64) -> Value {
    let named = obj(vec![
        ("index", Value::Int(0)),
        ("phase", Value::Str("After".into())),
        ("result", Value::Int(r)),
    ]);
    with(&node("Result", named), RETURNED, Value::Int(0))
}

/// `v` with "if you do", each test of the card paid and each read of it as the
/// permanent the put `r` made.
fn object(v: &Value, r: i64) -> Value {
    let took = Took { r, idx: None };
    let paid = |o: &Value| set(o, &took, "After").is_some();
    let is = |f: Value| {
        node(
            "ObjectMatches",
            obj(vec![("filter", f), ("object", made(r))]),
        )
    };
    let a = args(v);
    match kind(v) {
        Some("PaymentChosen") if a.int() == Some(r) => {
            return is(obj(vec![("kind", Value::Str("Any".into()))]));
        }
        Some("Compare") if above_none(field(a, "test")) => {
            let m = args(field(a, "left"));
            let counted = kind(field(a, "left")) == Some("CountObjects");
            if counted && kind(m) == Some("Matching") && paid(field(args(m), "objects")) {
                return is(field(args(m), "filter").clone());
            }
        }
        Some("Query") if field(a, "index").int() == Some(0) && paid(field(a, "objects")) => {
            return made(r);
        }
        _ if paid(v) => return node("One", made(r)),
        _ => {}
    }
    match v {
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| object(x, r)).collect()),
        Value::Obj(m) => {
            let each = |(k, x): &(String, Value)| {
                let done = kind(x) == Some("PaymentChosen") && args(x).int() == Some(r);
                if done || reads(x) {
                    crate::fields::read(x);
                }
                (k.clone(), object(x, r))
            };
            Value::Obj(m.iter().map(each).collect())
        }
        _ => v.clone(),
    }
}

/// Whether `test` is "more than none".
fn above_none(test: &Value) -> bool {
    let a = args(test);
    let n = field(a, "value");
    kind(test) == Some("Compare")
        && kind(n) == Some("Constant")
        && matches!(
            (field(a, "comparison").str(), args(n).int()),
            (Some("Greater"), Some(0)) | (Some("GreaterOrEqual"), Some(1))
        )
}
