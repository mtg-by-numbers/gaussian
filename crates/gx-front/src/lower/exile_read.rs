//! `gx-front::lower::exile_read`: the objects an exile moved, read by a
//! later instruction of the same body or of the `Optional` body it sits in
//! (CR 400.7, 406.1, 608.2c, 608.2d, 610.3a).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `InZone { zone: Exile, objects: Transition { phase: After, result: r } }` over an exile | `ObjSet::MovedWhere(i, Filter::Zone(Zone::Exile))` | 400.7, 406.1, 608.2c |
//! | the `Transition { phase: After, result: r }` a `ReturnAfter` names, exile and return in one `Optional` body ("you may exile target creature until this leaves") | `ObjSet::Moved(i)`, `i` the exile's effect index | 610.3a, 608.2d |
//! | the same `Transition`, exile and `ReturnAfter` both in a `ReflexiveTrigger`'s own body ("sacrifice a token. When you do, exile target creature until this leaves") | `ObjSet::Moved(i)`, `i` counted in that body | 603.12, 610.3a |
//!
//! The nodes are marked here with the mover's effect index; the lane's `set`
//! hook ([`super::lanes::m1_thisway`]) reads the mark.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::lanes::m1_thisway::{EFFECT, EXILERS, Swap, exiles, map_node, mover, with};
use crate::json::Value;
use crate::lower::ability::instructions;
use crate::lower::{args, kind, shape};

/// `n` when it is `InZone { zone: Exile, objects: Transition { phase: After, result: r } }`
/// naming an earlier `Move` to exile in `src[..limit]`, marked with `idx` (or
/// the mover's own index when `idx` is `None`; CR 400.7, 406.1, 608.2c).
pub(in crate::lower) fn exiled_in_zone(
    src: &[Value],
    limit: usize,
    n: &Value,
    idx: Option<i64>,
) -> Swap<Value> {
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
    let Some((i, op)) = mover(src, limit, r, EXILERS)? else {
        return Ok(None);
    };
    if !exiles(op) {
        return Ok(None);
    }
    let marked = with(t, EFFECT, Value::Int(idx.unwrap_or(i)));
    Ok(Some(with(n, "args", with(a, "objects", marked))))
}

/// Marks `Transition(After, r)` (alone or inside `Matching`) in `PlayCards`'s `cards`
/// when `r` names an earlier exile in `src[..limit]` (CR 400.7, 406.1, 608.2c, 608.2g).
pub(in crate::lower) fn play_cards_exiled(src: &[Value], limit: usize, op: &Value) -> Swap<Value> {
    if kind(op) != Some("PlayCards") {
        return Ok(None);
    }
    let a = args(op);
    let cards = a.get("cards").unwrap_or(&Value::Null);
    let (wrapped, t) = match kind(cards) {
        Some("Matching") => (true, args(cards).get("objects").unwrap_or(&Value::Null)),
        Some("Transition") => (false, cards),
        _ => return Ok(None),
    };
    let ok = kind(t) == Some("Transition")
        && t.get(EFFECT).is_none()
        && args(t).get("phase").and_then(Value::str) == Some("After");
    let Some(r) = ok
        .then(|| args(t).get("result").and_then(Value::int))
        .flatten()
    else {
        return Ok(None);
    };
    let Some((idx, _)) = mover(src, limit, r, EXILERS)?.filter(|(_, ex)| exiles(ex)) else {
        return Ok(None);
    };
    let m = with(t, EFFECT, Value::Int(idx));
    let new_cards = if wrapped {
        with(cards, "args", with(args(cards), "objects", m))
    } else {
        m
    };
    Ok(Some(with(op, "args", with(a, "cards", new_cards))))
}

/// Marks `InZone(Exile, Transition(After, r))` inside an `Optional` body when
/// `nested[0]` is the matching `Move` to exile (compiled at outer effect index
/// `base`, CR 400.7, 406.1, 608.2c, 608.2d).
pub(in crate::lower) fn exiled_in_optional(
    ins: &[Value],
    j: usize,
    nested: &[Value],
    inst: &Value,
    base: &mut Option<i64>,
) -> Swap<Value> {
    if kind(inst) != Some("Effect") {
        return Ok(None);
    }
    let a = args(inst);
    let op = a.get("operation").unwrap_or(&Value::Null);
    let read = |n: &Value, at: i64| -> Swap<Value> {
        match exiled_in_zone(nested, 1, n, Some(at))? {
            Some(m) => Ok(Some(m)),
            None => returned(nested, inst, n, at),
        }
    };
    let new = map_node(op, &mut |n| {
        if read(n, 0)?.is_none() {
            return Ok(None);
        }
        let idx = match *base {
            Some(i) => i,
            None => *base.insert(
                i64::try_from(instructions(&ins[..j])?.len())
                    .map_err(|_| shape("this way source"))?,
            ),
        };
        read(n, idx)
    })?;
    Ok(new.map(|new| with(inst, "args", with(a, "operation", new))))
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

/// `n` when `inst` is a `ReturnAfter` and `n` is the `Transition { phase:
/// After, result: r }` it names, `r` the exile `nested[0]` made: marked with
/// `at` (CR 610.3a, 608.2d).
fn returned(nested: &[Value], inst: &Value, n: &Value, at: i64) -> Swap<Value> {
    let named = kind(args(inst).get("operation").unwrap_or(&Value::Null)) == Some("ReturnAfter");
    if !named
        || kind(n) != Some("Transition")
        || n.get(EFFECT).is_some()
        || args(n).get("phase").and_then(Value::str) != Some("After")
    {
        return Ok(None);
    }
    let Some(r) = args(n).get("result").and_then(Value::int) else {
        return Ok(None);
    };
    match mover(nested, 1, r, EXILERS)? {
        Some((_, op)) if exiles(op) => Ok(Some(with(n, EFFECT, Value::Int(at)))),
        _ => Ok(None),
    }
}
