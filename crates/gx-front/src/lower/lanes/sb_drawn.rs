//! `gx-front::lower::lanes::sb_drawn`: "draw a card, then act on it"
//! (CR 121.6c, 614.11b, 701.20a, 701.9a).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `Transition { phase: After, result: r }` over a fixed-count `Draw` (`One(_)`, `Constant(n)`, `n` 1 or more) | `ObjSet::Moved(i)`, `i` the draw's effect index | 121.6c, 614.11b |
//! | `Matching { filter, Transition { phase: After, result: r } }` over a fixed-count `Draw` | `ObjSet::MovedWhere(i, filter)` | 121.6c, 608.2c |
//! | `InZone { zone: Hand, <that Transition> }` ("reveal them", "cast one of them") | `ObjSet::MovedWhere(i, Filter::Zone(Zone::Hand))` (`m1_thisway`) | 121.6c, 400.7, 608.2c |
//! | `Reveal { objects: <that Transition> }` | `Effect::Reveal(ObjSet::Moved(i))` | 701.20a, 121.6c |
//! | `DiscardObjects { objects: <that Transition> }` | `Effect::Discard(Discard::Objects(ObjSet::Moved(i)))` | 701.9a, 121.6c |
//!
//! The `ability` hook resolves references to an earlier fixed-count `Draw` in
//! the same body (in top-level effects, `If` conditions and branches, and
//! `Optional` bodies) by marking the `Transition` node with the draw's effect
//! index (`effect`) and a `drawn` flag so `m1_thisway::set` lowers the set and
//! [`effect`] lowers `Reveal` and `DiscardObjects`. `Operation::Reveal` and
//! `Operation::DiscardObjects` are in `lower::kinds::LOWERED`; any other
//! reveal or discard is for its reader to refuse.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::m1_thisway::{Swap, body_map, with};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::results;
use crate::lower::filter::set;
use crate::lower::{Refusal, args, kind};
use gx_ir::ability::Ability;
use gx_ir::discard::Discard;
use gx_ir::effect::Effect;

/// The parser kinds this lane lowers: none here (`Operation::Reveal` and
/// `Operation::DiscardObjects` are in `lower::kinds::LOWERED`).
pub const KINDS: &[&str] = &[];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    ..Hooks::NONE
};

/// The member `m1_thisway` reads for the effect index.
const EFFECT: &str = "effect";
/// The marker set on `Transition` nodes resolved to a fixed-count `Draw`.
const DRAWN: &str = "drawn";

/// Whether `inst` is a fixed-count `Draw` (`players: One(_)`, `amount: Constant(n)`, `n` 1 or more)
/// with `result == r`.
fn is_fixed_draw(inst: &Value, r: i64) -> bool {
    if kind(inst) != Some("Effect") {
        return false;
    }
    let a = args(inst);
    if a.get("result").and_then(Value::int) != Some(r) {
        return false;
    }
    let op = a.get("operation").unwrap_or(&Value::Null);
    if kind(op) != Some("Draw") {
        return false;
    }
    let oa = args(op);
    let players = oa.get("players").unwrap_or(&Value::Null);
    let amount = oa.get("amount").unwrap_or(&Value::Null);
    kind(players) == Some("One")
        && kind(amount) == Some("Constant")
        && args(amount).int().is_some_and(|n| n >= 1)
}

/// The effect index of the fixed-count `Draw` before `j` with `result == r`,
/// when it lowers to exactly one effect.
fn draw_index(ins: &[Value], j: usize, r: i64) -> Result<Option<i64>, Refusal> {
    let Some(i) = ins[..j].iter().position(|x| is_fixed_draw(x, r)) else {
        return Ok(None);
    };
    results::index(&ins[..i], &ins[..=i])
}

/// Whether `v` holds an unmarked `Transition` node anywhere.
fn has_unmarked_transition(v: &Value) -> bool {
    match v {
        Value::Obj(m) => {
            (kind(v) == Some("Transition") && v.get(EFFECT).is_none())
                || m.iter().any(|(_, x)| has_unmarked_transition(x))
        }
        Value::Arr(xs) => xs.iter().any(has_unmarked_transition),
        _ => false,
    }
}

/// An ability whose body references an earlier fixed-count `Draw`: lowered
/// from a copy whose references carry the draw's effect index.
fn ability(a: &Value) -> Answer<Ability> {
    if !has_unmarked_transition(a) {
        return None;
    }
    match body_map(a, rewrite) {
        Ok(Some(copy)) => Some(super::m1_thisway::lowered_copy(a, &copy)),
        Ok(None) => None,
        Err(e) => Some(Err(e)),
    }
}

/// The set in an `InZone` of a hand (drawn cards still there), or `v` itself.
fn bare(v: &Value) -> &Value {
    let a = args(v);
    if kind(v) == Some("InZone") && a.get("zone").and_then(Value::str) == Some("Hand") {
        a.get("objects").unwrap_or(&Value::Null)
    } else {
        v
    }
}

/// `Reveal` and `DiscardObjects` on a resolved fixed-count `Draw` transition,
/// or `DiscardObjects` on a `KeptSet` picked from one (`pick_set`).
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if !matches!(k, "Reveal" | "DiscardObjects") {
        return None;
    }
    let objects = a.get("objects").unwrap_or(&Value::Null);
    if k == "DiscardObjects" && kind(objects) == Some("KeptSet") {
        return Some(set(objects).map(|s| Effect::Discard(Box::new(Discard::Objects(s)))));
    }
    let drawn = bare(objects);
    if kind(drawn) != Some("Transition") || drawn.get(DRAWN).is_none() {
        return None;
    }
    Some(match k {
        "Reveal" => set(objects).map(Effect::Reveal),
        "DiscardObjects" => set(objects).map(|s| Effect::Discard(Box::new(Discard::Objects(s)))),
        _ => unreachable!(),
    })
}

/// Rewrites references to earlier fixed-count `Draw` instructions in `ins`.
fn rewrite(ins: &[Value]) -> Swap<Vec<Value>> {
    let mut out = ins.to_vec();
    let mut changed = false;
    for (j, inst) in ins.iter().enumerate() {
        if let Some(new) = rewrite_inst(ins, j, inst)? {
            out[j] = new;
            changed = true;
        }
    }
    Ok(changed.then_some(out))
}

/// Rewrites one instruction `inst` at enclosing position `j` of `ins`.
fn rewrite_inst(ins: &[Value], j: usize, inst: &Value) -> Swap<Value> {
    let a = args(inst);
    match kind(inst) {
        Some("Effect") => {
            let op = a.get("operation").unwrap_or(&Value::Null);
            let new = map_node(op, &mut |n| resolve(ins, j, n))?;
            Ok(new.map(|new| with(inst, "args", with(a, "operation", new))))
        }
        Some("If") => {
            let mut a_out = a.clone();
            let mut changed = false;
            let cond = a.get("condition").unwrap_or(&Value::Null);
            if let Some(new) = map_node(cond, &mut |n| resolve(ins, j, n))? {
                a_out = with(&a_out, "condition", new);
                changed = true;
            }
            for branch in ["then", "otherwise"] {
                let b = a.get(branch).unwrap_or(&Value::Null);
                if let Some(new) = rewrite_nested(ins, j, b)? {
                    a_out = with(&a_out, branch, new);
                    changed = true;
                }
            }
            Ok(changed.then(|| with(inst, "args", a_out)))
        }
        Some("Optional") => {
            let body = a.get("body").unwrap_or(&Value::Null);
            let new = rewrite_nested(ins, j, body)?;
            Ok(new.map(|new| with(inst, "args", with(a, "body", new))))
        }
        _ => Ok(None),
    }
}

/// Rewrites a nested `Body` (`{ instructions: [...] }`) against enclosing `ins[..j]`.
fn rewrite_nested(ins: &[Value], j: usize, body: &Value) -> Swap<Value> {
    let Some(nested) = body.get("instructions").and_then(Value::arr) else {
        return Ok(None);
    };
    let mut out = nested.to_vec();
    let mut changed = false;
    for x in &mut out {
        if let Some(new) = rewrite_inst(ins, j, x)? {
            *x = new;
            changed = true;
        }
    }
    Ok(changed.then(|| with(body, "instructions", Value::Arr(out))))
}

/// Maps `f` over `v` without descending into nested `instructions`.
fn map_node(v: &Value, f: &mut dyn FnMut(&Value) -> Swap<Value>) -> Swap<Value> {
    if let Some(new) = f(v)? {
        return Ok(Some(new));
    }
    match v {
        Value::Obj(m) => {
            let mut out: Option<Vec<(String, Value)>> = None;
            for (i, (k, x)) in m.iter().enumerate() {
                if k == "instructions" {
                    continue;
                }
                if let Some(new) = map_node(x, f)? {
                    out.get_or_insert_with(|| m.clone())[i].1 = new;
                }
            }
            Ok(out.map(Value::Obj))
        }
        Value::Arr(xs) => {
            let mut out: Option<Vec<Value>> = None;
            for (i, x) in xs.iter().enumerate() {
                if let Some(new) = map_node(x, f)? {
                    out.get_or_insert_with(|| xs.clone())[i] = new;
                }
            }
            Ok(out.map(Value::Arr))
        }
        _ => Ok(None),
    }
}

/// Marks a `Transition { phase: After, result: r }` (directly, in a `Matching`
/// or in an `InZone` of a hand) when `r` names an earlier fixed-count `Draw` in `ins[..j]`.
fn resolve(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    let in_hand = !std::ptr::eq(bare(n), n);
    if kind(n) == Some("Matching") || in_hand {
        let t = args(n).get("objects").unwrap_or(&Value::Null);
        let Some(marked) = mark_transition(ins, j, t)? else {
            return Ok(None);
        };
        return Ok(Some(with(n, "args", with(args(n), "objects", marked))));
    }
    mark_transition(ins, j, n)
}

/// Marks `t` with `EFFECT` and `DRAWN` when it is an unmarked `After`
/// `Transition` naming an earlier fixed-count `Draw`.
fn mark_transition(ins: &[Value], j: usize, t: &Value) -> Swap<Value> {
    if kind(t) != Some("Transition") || t.get(EFFECT).is_some() {
        return Ok(None);
    }
    let ta = args(t);
    if ta.get("phase").and_then(Value::str) != Some("After") {
        return Ok(None);
    }
    let Some(r) = ta.get("result").and_then(Value::int) else {
        return Ok(None);
    };
    let Some(idx) = draw_index(ins, j, r)? else {
        return Ok(None);
    };
    let marked = with(&with(t, EFFECT, Value::Int(idx)), DRAWN, Value::Bool(true));
    Ok(Some(marked))
}

