//! Excess damage dealt this way (CR 120.10, 608.2c).
//!
//! | parser form | IR |
//! |---|---|
//! | `ExcessDamage { result: r, to: Any }`, `r` an earlier `DealDamage` or fight | `Expr::Excess(i, None)`, `i` its effect index |
//! | the same `to: SameObject(target t)` | `Expr::Excess(i, Some(t))` |
//! | `ObjectMatches { object: target t, filter: DealtExcessBy(r) }` | the second form greater than 0 |
//!
//! [`marked`] gives the node the effect index as the "this way" lane does each of its own;
//! [`number`] reads the mark. A result that names no such instruction refuses.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use crate::json::Value;
use crate::lower::lanes::m1_thisway::{EFFECT, Swap, index, with};
use crate::lower::results::mover;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::arith::Expr;
use gx_ir::filter::ObjRef;
use gx_ir::value::Value as Num;

/// The operations that deal damage to the objects they name.
const STRIKES: &[&str] = &["DealDamage", "Keyword"];

/// Whether `v` is an unmarked read of excess damage.
pub(in crate::lower) fn is_read(v: &Value) -> bool {
    (kind(v) == Some("ExcessDamage") && v.get(EFFECT).is_none())
        || (kind(v) == Some("ObjectMatches")
            && args(v).get("filter").and_then(kind) == Some("DealtExcessBy"))
}

/// `ins` with each read of excess damage marked, in the arms of an instruction too; `None` when
/// there is none.
pub(in crate::lower) fn marked(ins: &[Value]) -> Swap<Vec<Value>> {
    let mut out: Option<Vec<Value>> = None;
    for (j, x) in ins.iter().enumerate() {
        if let Some(new) = within(ins, j, x)? {
            out.get_or_insert_with(|| ins.to_vec())[j] = new;
        }
    }
    Ok(out)
}

/// `v`, a part of instruction `j` of `ins`, with each read marked.
fn within(ins: &[Value], j: usize, v: &Value) -> Swap<Value> {
    if let Some(new) = resolve(ins, j, v)? {
        return Ok(Some(new));
    }
    match v {
        Value::Obj(m) => {
            let mut out: Option<Vec<(String, Value)>> = None;
            for (i, (_, x)) in m.iter().enumerate() {
                if let Some(new) = within(ins, j, x)? {
                    out.get_or_insert_with(|| m.clone())[i].1 = new;
                }
            }
            Ok(out.map(Value::Obj))
        }
        Value::Arr(xs) => {
            let mut out: Option<Vec<Value>> = None;
            for (i, x) in xs.iter().enumerate() {
                if let Some(new) = within(ins, j, x)? {
                    out.get_or_insert_with(|| xs.clone())[i] = new;
                }
            }
            Ok(out.map(Value::Arr))
        }
        _ => Ok(None),
    }
}

/// The marked copy of node `n`, read by instruction `j` of `ins`.
fn resolve(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    if !is_read(n) {
        return Ok(None);
    }
    crate::fields::read(n);
    let a = args(n);
    let test = kind(n) == Some("ObjectMatches");
    let r = match test {
        true => a.get("filter").map(args),
        false => a.get("result"),
    };
    let Some(r) = r.and_then(Value::int) else {
        return Ok(None);
    };
    let Some((at, op)) = mover(ins, j, r, STRIKES)? else {
        return Ok(None);
    };
    if let Some(action) = op.get("action")
        && action.get("Fight").is_none()
    {
        return Ok(None);
    }
    let node = |k: &str, a: Vec<(&str, Value)>| {
        let a = a.into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
        Value::Obj(vec![
            ("kind".to_owned(), Value::Str(k.to_owned())),
            ("args".to_owned(), Value::Obj(a)),
        ])
    };
    if !test {
        return Ok(Some(with(n, EFFECT, Value::Int(at))));
    }
    let object = a.get("object").cloned().unwrap_or(Value::Null);
    let same = Value::Obj(vec![
        ("kind".to_owned(), Value::Str("SameObject".to_owned())),
        ("args".to_owned(), object),
    ]);
    let dealt = node(
        "ExcessDamage",
        vec![("result", Value::Int(r)), ("to", same)],
    );
    let zero = Value::Obj(vec![
        ("kind".to_owned(), Value::Str("Constant".to_owned())),
        ("args".to_owned(), Value::Int(0)),
    ]);
    let greater = Value::Str("Greater".to_owned());
    let than = node("Compare", vec![("comparison", greater), ("value", zero)]);
    let left = with(&dealt, EFFECT, Value::Int(at));
    Ok(Some(node("Compare", vec![("left", left), ("test", than)])))
}

/// A marked `ExcessDamage` as a number.
pub(in crate::lower) fn number(v: &Value) -> Result<Num, Refusal> {
    let to = args(v).get("to").unwrap_or(&Value::Null);
    let of = match kind(to) {
        Some("Any") => None,
        Some("SameObject") => match crate::lower::filter::obj_ref(args(to))? {
            ObjRef::Target(t) => Some(t),
            _ => return Err(shape("excess damage dealt to")),
        },
        _ => return Err(shape("excess damage dealt to")),
    };
    Ok(Num::Expr(Box::new(Expr::Excess(index(v)?, of))))
}
