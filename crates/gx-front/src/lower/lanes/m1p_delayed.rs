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
use gx_ir::ability::{Ability, DelayedTrigger};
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
    set: Some(held_set),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The lane's own operation kinds a rewritten delayed trigger carries.
const OP: &str = "ReturnNextEnd";
const OP_HELD: &str = "DelayedHeld";
/// Internal `ObjectSet` marker written by [`held_created`] for `ObjSet::Held`.
const HELD_SET: &str = "DelayedHeldSet";

fn held_set(v: &Value) -> Answer<ObjSet> {
    (kind(v) == Some(HELD_SET)).then_some(Ok(ObjSet::Held))
}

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
        OP_HELD => Some(lower_held(a)),
        "CreateDelayedTrigger" if is_next_upkeep(a) => Some(lower_next_upkeep(a)),
        "CreateDelayedTrigger" if is_next_end_plain(a) => Some(lower_next_end(a, None)),
        "CreateDelayedTrigger" => Some(Err(denied())),
        _ => None,
    }
}

/// Whether `d` is a `CreateDelayedTrigger` starting immediately at any
/// player's next end step with no expiry and no intervening "if" (CR 603.7a).
fn is_next_end_step(d: &Value) -> bool {
    only(d, &["body", "event", "expires", "intervening_if", "start"])
        && d.get("start").and_then(Value::str) == Some("Immediately")
        && null(d.get("expires"))
        && null(d.get("intervening_if"))
        && next_end_step(d.get("event").unwrap_or(&Value::Null))
}

/// Whether `v` names a creating-body reference that a delayed trigger's body
/// cannot read without holding it explicitly (CR 603.7c).
fn has_outer_ref(v: &Value) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(has_outer_ref),
        Value::Obj(kv) => {
            matches!(kind(v), Some("Target" | "Targets" | "Created" | "Transition" | "Result" | "EventSubject" | "EventDestination" | "Query"))
                || kv.iter().any(|(_, x)| has_outer_ref(x))
        }
        _ => false,
    }
}

fn is_next_end_plain(d: &Value) -> bool {
    is_next_end_step(d) && !has_outer_ref(d.get("body").unwrap_or(&Value::Null))
}

fn lower_next_end(d: &Value, hold: Option<ObjSet>) -> Result<Effect, Refusal> {
    match crate::lower::ability::triggered(d, d.get("event").unwrap_or(&Value::Null))? {
        Ability::Triggered { event, body } => Ok(Effect::DelayedTrigger(Box::new(DelayedTrigger {
            event,
            body,
            subject: None,
            once: true,
            next: true,
            hold,
        }))),
        _ => Err(denied()),
    }
}

/// Whether `d` is a `CreateDelayedTrigger` starting next turn on any player's
/// upkeep with no expiry and no intervening "if" (CR 603.7a, 603.7b).
fn is_next_upkeep(d: &Value) -> bool {
    let ev = d.get("event").unwrap_or(&Value::Null);
    let Some(t) = ev.get("Turn") else {
        return false;
    };
    only(d, &["body", "event", "expires", "intervening_if", "start"])
        && d.get("start").and_then(Value::str) == Some("NextTurn")
        && null(d.get("expires"))
        && null(d.get("intervening_if"))
        && ev.obj().is_some_and(|m| m.len() == 1)
        && only(t, &["players", "point"])
        && t.get("point").and_then(Value::str) == Some("UpkeepBegins")
        && t.get("players").is_some_and(|p| kind(p) == Some("All"))
}

/// Whether `v` holds any `Target` or `Targets` reference (CR 603.7c).
fn has_target_ref(v: &Value) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(has_target_ref),
        Value::Obj(kv) => {
            matches!(kind(v), Some("Target" | "Targets"))
                || kv.iter().any(|(_, x)| has_target_ref(x))
        }
        _ => false,
    }
}

/// Counts `NextTurn` `CreateDelayedTrigger` nodes in `v`: `(total, lowered)`.
fn scan_next_turn(v: &Value, total: &mut usize, ok: &mut usize) {
    if let Value::Obj(kv) = v {
        if kind(v) == Some("CreateDelayedTrigger")
            && args(v).get("start").and_then(Value::str) == Some("NextTurn")
        {
            *total += 1;
            let d = args(v);
            if is_next_upkeep(d) && !has_target_ref(d.get("body").unwrap_or(&Value::Null)) {
                *ok += 1;
            }
        }
        kv.iter().for_each(|(_, x)| scan_next_turn(x, total, ok));
    } else if let Value::Arr(xs) = v {
        xs.iter().for_each(|x| scan_next_turn(x, total, ok));
    }
}

/// Exempts `DelayedStart::NextTurn` only when every `NextTurn` delayed trigger
/// in `a` is a next-upkeep trigger whose body reads no creating target.
fn exempt(a: &Value, k: &str) -> bool {
    if k != "DelayedStart::NextTurn" {
        return false;
    }
    let (mut total, mut ok) = (0, 0);
    scan_next_turn(a, &mut total, &mut ok);
    total > 0 && total == ok
}

fn lower_next_upkeep(d: &Value) -> Result<Effect, Refusal> {
    if has_target_ref(d.get("body").unwrap_or(&Value::Null)) {
        return Err(shape("delayed trigger reads the creating targets"));
    }
    let ev = d.get("event").unwrap_or(&Value::Null);
    match crate::lower::ability::triggered(d, ev)? {
        Ability::Triggered { event, body } => Ok(Effect::DelayedTrigger(Box::new(DelayedTrigger {
            event,
            body,
            subject: None,
            once: true,
            next: true,
            hold: None,
        }))),
        _ => Err(shape("delayed trigger ability")),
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

fn lower_held(a: &Value) -> Result<Effect, Refusal> {
    let i = a
        .get("effect")
        .and_then(Value::int)
        .and_then(|i| u8::try_from(i).ok())
        .ok_or_else(denied)?;
    lower_next_end(a.get("delayed").ok_or_else(denied)?, Some(ObjSet::Created(i)))
}

/// Replaces the sole `Created(r)` in `v` with [`HELD_SET`]; returns `None` if
/// another outer reference or a second `Created` id appears.
fn swap_created(v: &Value, seen: &mut Option<i64>) -> Option<Value> {
    match v {
        Value::Arr(xs) => xs.iter().map(|x| swap_created(x, seen)).collect::<Option<Vec<_>>>().map(Value::Arr),
        Value::Obj(kv) => match kind(v) {
            Some("Created") => {
                let r = args(v).int()?;
                if seen.is_some_and(|p| p != r) {
                    return None;
                }
                *seen = Some(r);
                Some(Value::Obj(vec![("kind".to_owned(), Value::Str(HELD_SET.into()))]))
            }
            Some("Target" | "Targets" | "Transition" | "Result" | "EventSubject" | "EventDestination" | "Query") => None,
            _ => kv.iter().map(|(k, x)| Some((k.clone(), swap_created(x, seen)?))).collect::<Option<Vec<_>>>().map(Value::Obj),
        },
        other => Some(other.clone()),
    }
}

/// Rewrites a next-end-step `CreateDelayedTrigger` referencing only `Created(r)`
/// of a single earlier `CreateTokens` into [`OP_HELD`] (CR 603.7c, 400.7).
fn held_created(ins: &[Value], j: usize, inst: &Value, d: &Value) -> Option<Value> {
    if !is_next_end_step(d) {
        return None;
    }
    let mut r = None;
    let body2 = swap_created(d.get("body")?, &mut r)?;
    let r = r?;
    let before = ins.get(..j)?;
    let is_create = |x: &Value| {
        kind(x) == Some("Effect")
            && kind(args(x).get("operation").unwrap_or(&Value::Null)) == Some("CreateTokens")
    };
    let i = before
        .iter()
        .position(|x| is_create(x) && args(x).get("result").and_then(Value::int) == Some(r))?;
    if before.iter().filter(|x| is_create(x)).count() != 1 {
        return None;
    }
    let n = instructions(before.get(..i)?).ok()?.len();
    if instructions(before.get(..=i)?).ok()?.len() != n + 1 {
        return None;
    }
    let at = |k: &str, v: Value| (k.to_owned(), v);
    let op = Value::Obj(vec![
        at("kind", Value::Str(OP_HELD.into())),
        at("args", Value::Obj(vec![
            at("effect", Value::Int(i64::try_from(n).ok()?)),
            at("delayed", with(d, "body", body2)),
        ])),
    ]);
    Some(with(inst, "args", with(args(inst), "operation", op)))
}

/// The instructions with each delayed return or held next-end-step trigger
/// rewritten; `Ok(None)` when the body holds none needing a rewrite.
fn rewrite(ins: &[Value]) -> Result<Option<Vec<Value>>, Refusal> {
    let mut out: Option<Vec<Value>> = None;
    for (j, inst) in ins.iter().enumerate() {
        let op = args(inst).get("operation").unwrap_or(&Value::Null);
        if kind(inst) != Some("Effect") || kind(op) != Some("CreateDelayedTrigger") {
            continue;
        }
        let d = args(op);
        if is_next_upkeep(d) {
            continue;
        }
        let new = match one(ins, j, inst, d) {
            Ok(v) => v,
            Err(_) => match held_created(ins, j, inst, d) {
                Some(v) => v,
                None if is_next_end_plain(d) => continue,
                None => return Err(denied()),
            },
        };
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
