//! `gx-front::lower::lanes::m1p_delayed`: the M1P-17 lane's lowering (CR
//! 603.7, 603.7a, 610.3, 400.7).
//!
//! "Exile target creature. Return it to the battlefield under its owner's
//! control at the beginning of the next end step" is two instructions of the
//! release: a `Move` to exile with result `r`, then a `CreateDelayedTrigger`
//! starting at once, on the beginning of any player's end step, whose one
//! instruction moves the `Transition` of `r` from exile to the battlefield
//! under its owner's control.
//!
//! The pair lowers to the exile and one `Effect::ReturnAtNextEndStep { set:
//! Moved(i), under_owner: true }`, `i` the exile's effect index (CR 603.7a,
//! 610.3). The `ability` hook rewrites the delayed instruction into the lane's
//! own operation kind `ReturnNextEnd` carrying `i` (found as `m1_thisway` finds
//! a mover); the `effect` hook lowers that. A delayed trigger of any other
//! start, expiry, intervening if, event (an upkeep, "your next end step"),
//! body, arrival (tapped, counters, states, another controller) or controller,
//! one that names no earlier exile of its own body, and one nested in a
//! conditional, a choice or a modal body refuses `shape:delayed return`.
//!
//! Design: [08-triggers.md](../../../../../docs/hld/08-triggers.md).

use super::m1_thisway::{body_map, with};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::{ability as lower_ability, instructions};
use crate::lower::{Refusal, args, kind, null, shape};
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::ObjSet;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[
    "Operation::CreateDelayedTrigger",
    "DelayedStart::Immediately",
    "ObjectSet::InZone",
];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    ..Hooks::NONE
};

/// The lane's own operation kind a rewritten delayed return carries.
const OP: &str = "ReturnNextEnd";

/// The refusal of every delayed trigger this lane does not lower.
fn denied() -> Refusal {
    shape("delayed return")
}

/// An ability holding the pair, lowered from a copy with the pair rewritten.
fn ability(a: &Value) -> Answer<Ability> {
    match body_map(a, rewrite) {
        Ok(Some(copy)) => Some(lower_ability(&copy)),
        Ok(None) => None,
        Err(e) => Some(Err(e)),
    }
}

/// The rewritten operation as an effect; any delayed trigger left unrewritten
/// refuses.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    match k {
        OP => Some(lower(a)),
        "CreateDelayedTrigger" => Some(Err(denied())),
        _ => None,
    }
}

fn lower(a: &Value) -> Result<Effect, Refusal> {
    let i = a
        .get("effect")
        .and_then(Value::int)
        .and_then(|i| u8::try_from(i).ok())
        .ok_or_else(denied)?;
    Ok(Effect::ReturnAtNextEndStep {
        set: ObjSet::Moved(i),
        under_owner: true,
    })
}

/// The instructions with each delayed return rewritten; `Ok(None)` when the
/// body holds no delayed trigger of its own.
fn rewrite(ins: &[Value]) -> Result<Option<Vec<Value>>, Refusal> {
    let mut out: Option<Vec<Value>> = None;
    for (j, inst) in ins.iter().enumerate() {
        let op = args(inst).get("operation").unwrap_or(&Value::Null);
        if kind(inst) != Some("Effect") || kind(op) != Some("CreateDelayedTrigger") {
            continue;
        }
        let new = one(ins, j, inst, args(op))?;
        if let Some(slot) = out.get_or_insert_with(|| ins.to_vec()).get_mut(j) {
            *slot = new;
        }
    }
    Ok(out)
}

/// Whether object `v` has no member outside `keys` that carries anything.
fn only(v: &Value, keys: &[&str]) -> bool {
    v.obj().is_none_or(|m| {
        m.iter()
            .all(|(k, x)| keys.contains(&k.as_str()) || x.is_null())
    })
}

/// The delayed trigger `d` (the instruction at `j` of `ins`) as the lane's
/// operation, or its refusal.
fn one(ins: &[Value], j: usize, inst: &Value, d: &Value) -> Result<Value, Refusal> {
    let body = d.get("body").and_then(|b| b.get("instructions"));
    let [moved] = body.and_then(Value::arr).unwrap_or(&[]) else {
        return Err(denied());
    };
    let immediate = d.get("start").and_then(Value::str) == Some("Immediately");
    if !null(d.get("expires"))
        || !null(d.get("intervening_if"))
        || !immediate
        || !next_end_step(d.get("event").unwrap_or(&Value::Null))
    {
        return Err(denied());
    }
    let i = exile_index(ins, j, returned(moved)?)?;
    let at = |k: &str, v: Value| (k.to_owned(), v);
    let op = Value::Obj(vec![
        at("kind", Value::Str(OP.into())),
        at("args", Value::Obj(vec![at("effect", Value::Int(i))])),
    ]);
    Ok(with(inst, "args", with(args(inst), "operation", op)))
}

/// Whether `ev` is the beginning of any player's end step (CR 513.1).
fn next_end_step(ev: &Value) -> bool {
    let Some(t) = ev.get("Turn") else {
        return false;
    };
    only(t, &["players", "point"])
        && ev.obj().is_some_and(|m| m.len() == 1)
        && t.get("point").and_then(Value::str) == Some("EndStepBegins")
        && t.get("players").is_some_and(|p| kind(p) == Some("All"))
}

/// The result `r` a delayed instruction returns from exile: a plain `Move` of
/// the `Transition` of `r` from exile to the battlefield under its owner's
/// control, untapped, with no counters or states.
fn returned(inst: &Value) -> Result<i64, Refusal> {
    let op = args(inst).get("operation").unwrap_or(&Value::Null);
    let m = args(op);
    let to = m.get("destination").and_then(|d| d.get("Battlefield"));
    let to = to.unwrap_or(&Value::Null);
    let from = m.get("objects").unwrap_or(&Value::Null);
    let moved = args(from).get("objects").unwrap_or(&Value::Null);
    let arrival = to.get("arrival").unwrap_or(&Value::Null);
    let clean = crate::lower::empty(arrival.get("counters"))
        && crate::lower::empty(arrival.get("states"))
        && null(arrival.get("controller"))
        && matches!(
            arrival.get("tapped"),
            None | Some(Value::Null | Value::Bool(false))
        )
        && only(arrival, &["counters", "states", "controller", "tapped"]);
    let plain = kind(inst) == Some("Effect")
        && kind(op) == Some("Move")
        && only(m, &["destination", "objects", "qualifiers"])
        && crate::lower::empty(m.get("qualifiers"))
        && only(to, &["arrival", "controller"])
        && to.get("controller").and_then(Value::str) == Some("Owner")
        && kind(from) == Some("InZone")
        && args(from).get("zone").and_then(Value::str) == Some("Exile")
        && kind(moved) == Some("Transition")
        && args(moved).get("phase").and_then(Value::str) == Some("After");
    match args(moved).get("result").and_then(Value::int) {
        Some(r) if plain && clean => Ok(r),
        _ => Err(denied()),
    }
}

/// The effect index of the exile before instruction `j` of `ins` whose result
/// is `r`: a `Move` to exile that lowers to exactly one effect (CR 608.2c).
fn exile_index(ins: &[Value], j: usize, r: i64) -> Result<i64, Refusal> {
    let before = ins.get(..j).unwrap_or(&[]);
    let i = before
        .iter()
        .position(|x| kind(x) == Some("Effect") && args(x).get("result").and_then(Value::int) == Some(r))
        .ok_or_else(denied)?;
    let op = args(before.get(i).unwrap_or(&Value::Null))
        .get("operation")
        .unwrap_or(&Value::Null);
    let exiles = args(op)
        .get("destination")
        .is_some_and(|d| d.get("Exile").is_some());
    if kind(op) != Some("Move") || !exiles {
        return Err(denied());
    }
    let n = instructions(before.get(..i).unwrap_or(&[]))?.len();
    if instructions(before.get(..=i).unwrap_or(&[]))?.len() != n + 1 {
        return Err(denied());
    }
    i64::try_from(n).map_err(|_| denied())
}
