//! `gx-front::lower::lanes::m1_t12`: the M1T-12 lane's lowering: a reflexive
//! trigger, "when you do, ..." (CR 603.12).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `ReflexiveTrigger { performed: r, announcement, body, condition: null }` after the instruction whose `result` is `r` | `Effect::Reflexive { after, body }`, `after` the effect index of that instruction in the list holding the trigger, `body` lowered with the announcement's own targets | 603.12 |
//!
//! The release names the instruction whose doing fires the trigger by its
//! `result` id; the IR names it by its index among the effects of the list that
//! holds the trigger (a body, the steps of an `Optional`, an `If` arm). The
//! shared lowering keeps no id map, so the `ability` hook resolves the id of
//! every reflexive trigger in a spell, a trigger or an activated ability's own
//! body before the shared lowering runs, as the "this way" lane does
//! (`m1_thisway`): it finds the instruction, lowers the list's prefix to learn
//! its effect index, and hands the shared lowering a copy whose trigger carries
//! the index in an `after` member. The `effect` hook reads the member; a trigger
//! without one (no such earlier instruction, an instruction that lowers to more
//! than one effect, a trigger inside another reflexive trigger's body) refuses
//! `shape:reflexive index`, and a condition on the trigger refuses
//! `shape:reflexive condition`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::m1_thisway::{Swap, body_map, with};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::{ability as lower_ability, announcement, body, instructions};
use crate::lower::{Refusal, args, kind, null, shape};
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["Operation::ReflexiveTrigger"];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    ..Hooks::NONE
};

/// The member a resolved trigger carries: the index of the instruction whose
/// doing fires it.
const AFTER: &str = "after";

/// An ability with a reflexive trigger no index resolves: lowered from a copy
/// whose triggers carry it; `None` for any other.
fn ability(a: &Value) -> Answer<Ability> {
    if !refers(a) {
        return None;
    }
    match body_map(a, mark) {
        Ok(Some(copy)) => Some(lower_ability(&copy)),
        Ok(None) => None,
        Err(e) => Some(Err(e)),
    }
}

/// A `ReflexiveTrigger` operation: its effect.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    (k == "ReflexiveTrigger").then(|| reflexive(a))
}

/// CR 603.12: the controller's trigger, with its own targets, after the
/// instruction `after` was performed.
fn reflexive(a: &Value) -> Result<Effect, Refusal> {
    if !null(a.get("condition")) {
        return Err(shape("reflexive condition"));
    }
    let after = a
        .get(AFTER)
        .and_then(Value::int)
        .and_then(|i| u8::try_from(i).ok())
        .ok_or_else(|| shape("reflexive index"))?;
    let targets = announcement(a.get("announcement"))?;
    Ok(Effect::Reflexive {
        after,
        body: Box::new(body(a.get("body"), targets)?),
    })
}

/// Whether `v` holds a `ReflexiveTrigger` operation with no index.
fn refers(v: &Value) -> bool {
    match v {
        Value::Obj(m) => {
            (kind(v) == Some("ReflexiveTrigger") && args(v).get(AFTER).is_none())
                || m.iter().any(|(_, x)| refers(x))
        }
        Value::Arr(xs) => xs.iter().any(refers),
        _ => false,
    }
}

/// The instructions with every resolvable reflexive trigger marked, in this
/// list and in the lists an `Optional` or an `If` holds.
fn mark(ins: &[Value]) -> Swap<Vec<Value>> {
    let mut out = ins.to_vec();
    let mut changed = false;
    for (j, inst) in ins.iter().enumerate() {
        let new = match kind(inst) {
            Some("Effect") => marked_effect(ins, j)?,
            Some("Optional") => nested(inst, &["body"])?,
            Some("If") => nested(inst, &["then", "otherwise"])?,
            _ => None,
        };
        if let Some(new) = new {
            out[j] = new;
            changed = true;
        }
    }
    Ok(changed.then_some(out))
}

/// The instruction `inst` with the lists under `keys` of its arguments marked.
fn nested(inst: &Value, keys: &[&str]) -> Swap<Value> {
    let mut a = args(inst).clone();
    let mut changed = false;
    for k in keys {
        let list = a.get(k).unwrap_or(&Value::Null);
        let Some(ins) = list.get("instructions").and_then(Value::arr) else {
            continue;
        };
        if let Some(new) = mark(ins)? {
            a = with(&a, k, with(list, "instructions", Value::Arr(new)));
            changed = true;
        }
    }
    Ok(changed.then(|| with(inst, "args", a)))
}

/// Instruction `j` of `ins` with its reflexive trigger's index set, when it is
/// one with none.
fn marked_effect(ins: &[Value], j: usize) -> Swap<Value> {
    let inst = &ins[j];
    let x = args(inst);
    let op = x.get("operation").unwrap_or(&Value::Null);
    if kind(op) != Some("ReflexiveTrigger") || args(op).get(AFTER).is_some() {
        return Ok(None);
    }
    let i = index(ins, j, args(op).get("performed").and_then(Value::int))?;
    let op = with(op, "args", with(args(op), AFTER, Value::Int(i)));
    Ok(Some(with(inst, "args", with(x, "operation", op))))
}

/// The effect index of the instruction before `j` whose `result` is `r`: it
/// must lower to exactly one effect, so the index names it.
fn index(ins: &[Value], j: usize, r: Option<i64>) -> Result<i64, Refusal> {
    let at = r
        .and_then(|r| {
            ins[..j].iter().position(|x| {
                kind(x) == Some("Effect") && args(x).get("result").and_then(Value::int) == Some(r)
            })
        })
        .ok_or_else(|| shape("reflexive index"))?;
    let before = instructions(&ins[..at])?.len();
    let through = instructions(&ins[..=at])?.len();
    if through != before + 1 {
        return Err(shape("reflexive index"));
    }
    i64::try_from(before).map_err(|_| shape("reflexive index"))
}
