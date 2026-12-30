//! `gx-front::lower::exile_read`: the objects an exile moved, read by a
//! later instruction of the same body (CR 400.7, 406.1, 608.2c).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `InZone { zone: Exile, objects: Transition { phase: After, result: r } }` over an exile | `ObjSet::MovedWhere(i, Filter::Zone(Zone::Exile))` | 400.7, 406.1, 608.2c |
//! | any set in a `ReflexiveTrigger`'s own body ("sacrifice a token. When you do, exile target creature until this leaves") | as in an ability's body, `i` counted in that body | 603.12, 610.3a |
//!
//! The nodes are marked here with the mover's effect index; the lane's `set`
//! hook ([`super::lanes::m1_thisway`]) reads the mark.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::lanes::m1_thisway::{EFFECT, Swap, exiles, with};
use super::results::mover;
use crate::json::Value;
use crate::lower::{args, kind};

/// `n` when it is `InZone { zone: Exile, objects: Transition { phase: After, result: r } }`
/// naming an earlier `Move` or `Counter` to exile in `src[..limit]`, marked with the mover's index
/// (CR 400.7, 406.1, 608.2c, 701.6a).
pub(in crate::lower) fn exiled_in_zone(src: &[Value], limit: usize, n: &Value) -> Swap<Value> {
    if kind(n) != Some("InZone") {
        return Ok(None);
    }
    let a = args(n);
    let t = a.get("objects").unwrap_or(&Value::Null);
    if a.get("zone").and_then(Value::str) != Some("Exile")
        || kind(t) != Some("Transition")
        || t.get(EFFECT).is_some()
        || args(t).get("phase").and_then(Value::str) != Some("After")
    {
        return Ok(None);
    }
    let Some(r) = args(t).get("result").and_then(Value::int) else {
        return Ok(None);
    };
    let Some((i, op)) = mover(src, limit, r, &["Move", "Counter"])? else {
        return Ok(None);
    };
    if !exiles(op) {
        return Ok(None);
    }
    let marked = with(t, EFFECT, Value::Int(i));
    Ok(Some(with(n, "args", with(a, "objects", marked))))
}

/// A `ReflexiveTrigger` operation with its own body's references marked by
/// `f`: the trigger's body is a body of its own, its effects numbered from 0
/// (CR 603.12, 608.2c, 610.3a). `None` when `f` marks nothing.
pub(in crate::lower) fn reflexive_body(
    op: &Value,
    f: fn(&[Value]) -> Swap<Vec<Value>>,
) -> Swap<Value> {
    let a = args(op);
    let body = a.get("body").unwrap_or(&Value::Null);
    let Some(ins) = body.get("instructions").and_then(Value::arr) else {
        return Ok(None);
    };
    Ok(f(ins)?.map(|new| {
        let body = with(body, "instructions", Value::Arr(new));
        with(op, "args", with(a, "body", body))
    }))
}
