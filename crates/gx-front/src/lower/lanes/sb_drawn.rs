//! `gx-front::lower::lanes::sb_drawn`: "draw a card, then act on it"
//! (CR 121.6c, 614.11b, 701.20a, 701.9a).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `Transition { phase: After, result: r }` over a single-card `Draw` (`One(_)`, `Constant(1)`) | `ObjSet::Moved(i)`, `i` the draw's effect index | 121.6c, 614.11b |
//! | `Matching { filter, Transition { phase: After, result: r } }` over a single-card `Draw` | `ObjSet::MovedWhere(i, filter)` | 121.6c, 608.2c |
//! | `Reveal { objects: <that Transition> }` | `Effect::Reveal(ObjSet::Moved(i))` | 701.20a, 121.6c |
//! | `DiscardObjects { objects: <that Transition> }` | `Effect::Discard(Discard::Objects(ObjSet::Moved(i)))` | 701.9a, 121.6c |
//!
//! The `ability` hook resolves references to an earlier single-card `Draw` in
//! the same body (in top-level effects, `If` conditions and branches, and
//! `Optional` bodies) by marking the `Transition` node with the draw's effect
//! index (`effect`) and a `drawn` flag so `m1_thisway::set` lowers the set and
//! [`effect`] lowers `Reveal` and `DiscardObjects`. `Operation::Reveal` and
//! `Operation::DiscardObjects` are exempted only inside an ability whose every
//! occurrence of them acts on a single-card `Draw` ([`exempt`]); any other
//! reveal or discard keeps its refusal by name.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::m1_thisway::{Swap, body_map, index, with};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::instructions;
use crate::lower::filter::set as filter_set;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::ability::Ability;
use gx_ir::discard::Discard;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjSet, Zone};

/// The parser kinds this lane lowers: none globally (`Operation::Reveal` and
/// `Operation::DiscardObjects` are exempted per ability by [`exempt`]).
pub const KINDS: &[&str] = &[];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    set: Some(set),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The member `m1_thisway` reads for the effect index.
const EFFECT: &str = "effect";
/// The marker set on `Transition` nodes resolved to a fixed-count `Draw`.
const DRAWN: &str = "drawn";

/// Whether `inst` is a fixed-count `Draw` (`players: One(_)`, `amount: Constant(n)`
/// with `n >= 1`) with `result == r`.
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
    let before = instructions(&ins[..i])?.len();
    if instructions(&ins[..=i])?.len() != before + 1 {
        return Ok(None);
    }
    i64::try_from(before)
        .map(Some)
        .map_err(|_| shape("this way source"))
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

/// An ability whose body references an earlier single-card `Draw`: lowered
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

/// Whether `v` is `InZone { zone: Hand, objects: Transition(DRAWN) }`.
fn is_drawn_in_hand(v: &Value) -> bool {
    if kind(v) != Some("InZone") {
        return false;
    }
    let a = args(v);
    a.get("zone").and_then(Value::str) == Some("Hand")
        && a.get("objects")
            .is_some_and(|t| kind(t) == Some("Transition") && t.get(DRAWN).is_some())
}

/// `InZone { zone: Hand, objects: Transition(DRAWN) }` lowered to
/// `ObjSet::MovedWhere(i, Filter::Zone(Zone::Hand))` (CR 121.6c, 400.7, 608.2c).
fn set(v: &Value) -> Answer<ObjSet> {
    if !is_drawn_in_hand(v) {
        return None;
    }
    let t = args(v).get("objects").unwrap_or(&Value::Null);
    crate::fields::read(args(t));
    Some(index(t).map(|i| ObjSet::MovedWhere(i, Box::new(Filter::Zone(Zone::Hand)))))
}

/// `Reveal` and `DiscardObjects` on a resolved `Draw` transition (bare or in hand).
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if !matches!(k, "Reveal" | "DiscardObjects") {
        return None;
    }
    let objects = a.get("objects").unwrap_or(&Value::Null);
    let bare = kind(objects) == Some("Transition") && objects.get(DRAWN).is_some();
    if !bare && !(k == "Reveal" && is_drawn_in_hand(objects)) {
        return None;
    }
    Some(match k {
        "Reveal" => filter_set(objects).map(Effect::Reveal),
        "DiscardObjects" => {
            filter_set(objects).map(|s| Effect::Discard(Box::new(Discard::Objects(s))))
        }
        _ => unreachable!(),
    })
}

/// Rewrites references to earlier single-card `Draw` instructions in `ins`.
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

/// Marks a `Transition { phase: After, result: r }` (directly, inside
/// `Matching`, or inside `InZone { zone: Hand }`) when `r` names an earlier
/// fixed-count `Draw` in `ins[..j]`.
fn resolve(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    if kind(n) == Some("Matching") {
        let t = args(n).get("objects").unwrap_or(&Value::Null);
        let Some(marked) = mark_transition(ins, j, t)? else {
            return Ok(None);
        };
        return Ok(Some(with(n, "args", with(args(n), "objects", marked))));
    }
    if kind(n) == Some("InZone") && args(n).get("zone").and_then(Value::str) == Some("Hand") {
        let t = args(n).get("objects").unwrap_or(&Value::Null);
        let Some(marked) = mark_transition(ins, j, t)? else {
            return Ok(None);
        };
        return Ok(Some(with(n, "args", with(args(n), "objects", marked))));
    }
    mark_transition(ins, j, n)
}

/// Marks `t` with `EFFECT` and `DRAWN` when it is an unmarked `After`
/// `Transition` naming an earlier single-card `Draw`.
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

/// Extracts the own top-level instruction slice of a spell, activated or
/// triggered ability (unwrapping `WithPresentation` and `DungeonRoom`).
fn own_instructions(a: &Value) -> Option<&[Value]> {
    let x = args(a);
    match kind(a) {
        Some("WithPresentation") => own_instructions(x.get("ability").unwrap_or(&Value::Null)),
        Some("DungeonRoom") => own_instructions(x.get("body").unwrap_or(&Value::Null)),
        Some("Spell" | "Activated" | "Triggered") => {
            let own = match kind(a) {
                Some("Spell") => crate::lower::null(x.get("announcement").and_then(|n| n.get("modes"))),
                Some("Triggered") => {
                    crate::lower::null(x.get("intervening_if"))
                        && crate::lower::flow::filtered(x.get("event").unwrap_or(&Value::Null))
                            .is_none()
                }
                _ => true,
            };
            let body = x.get("body").unwrap_or(&Value::Null);
            body.get("instructions")
                .and_then(Value::arr)
                .filter(|_| own)
        }
        _ => None,
    }
}

/// Whether `objects` is `Transition { phase: After, result: r }` (or
/// `InZone { zone: Hand }` wrapping one) naming an earlier fixed-count `Draw`
/// in `ins[..j]`.
fn is_drawn_transition(ins: &[Value], j: usize, objects: &Value) -> bool {
    let t = if kind(objects) == Some("InZone")
        && args(objects).get("zone").and_then(Value::str) == Some("Hand")
    {
        args(objects).get("objects").unwrap_or(&Value::Null)
    } else {
        objects
    };
    if kind(t) != Some("Transition") {
        return false;
    }
    let ta = args(t);
    if ta.get("phase").and_then(Value::str) != Some("After") {
        return false;
    }
    let Some(r) = ta.get("result").and_then(Value::int) else {
        return false;
    };
    ins[..j].iter().any(|x| is_fixed_draw(x, r))
}

/// Checks every occurrence of `op_kind` (`"Reveal"` or `"DiscardObjects"`)
/// inside `inst` (at enclosing index `j` of `ins`): returns `(seen, all_ok)`.
fn check_inst(ins: &[Value], j: usize, inst: &Value, op_kind: &str) -> (bool, bool) {
    let a = args(inst);
    match kind(inst) {
        Some("Effect") => {
            let op = a.get("operation").unwrap_or(&Value::Null);
            if kind(op) == Some(op_kind) {
                let objects = args(op).get("objects").unwrap_or(&Value::Null);
                return (true, is_drawn_transition(ins, j, objects));
            }
            (false, !contains_op(op, op_kind))
        }
        Some("If") => {
            let cond = a.get("condition").unwrap_or(&Value::Null);
            if contains_op(cond, op_kind) {
                return (true, false);
            }
            let mut seen = false;
            let mut ok = true;
            for branch in ["then", "otherwise"] {
                let b = a.get(branch).unwrap_or(&Value::Null);
                let (s, o) = check_nested(ins, j, b, op_kind);
                seen |= s;
                ok &= o;
            }
            (seen, ok)
        }
        Some("Optional") => check_nested(ins, j, a.get("body").unwrap_or(&Value::Null), op_kind),
        _ => (false, !contains_op(inst, op_kind)),
    }
}

fn check_nested(ins: &[Value], j: usize, body: &Value, op_kind: &str) -> (bool, bool) {
    let Some(nested) = body.get("instructions").and_then(Value::arr) else {
        return (false, true);
    };
    let mut seen = false;
    let mut ok = true;
    for x in nested {
        let (s, o) = check_inst(ins, j, x, op_kind);
        seen |= s;
        ok &= o;
    }
    (seen, ok)
}

fn contains_op(v: &Value, op_kind: &str) -> bool {
    match v {
        Value::Obj(m) => {
            (kind(v) == Some("Effect")
                && kind(args(v).get("operation").unwrap_or(&Value::Null)) == Some(op_kind))
                || m.iter().any(|(_, x)| contains_op(x, op_kind))
        }
        Value::Arr(xs) => xs.iter().any(|x| contains_op(x, op_kind)),
        _ => false,
    }
}

/// Exempts `Operation::Reveal` or `Operation::DiscardObjects` only when every
/// occurrence of it in ability `a` acts on an earlier single-card `Draw`.
fn exempt(a: &Value, k: &str) -> bool {
    let op_kind = match k {
        "Operation::Reveal" => "Reveal",
        "Operation::DiscardObjects" => "DiscardObjects",
        _ => return false,
    };
    let Some(ins) = own_instructions(a) else {
        return false;
    };
    let mut seen = false;
    for (j, inst) in ins.iter().enumerate() {
        let (s, ok) = check_inst(ins, j, inst, op_kind);
        if !ok {
            return false;
        }
        seen |= s;
    }
    seen
}
