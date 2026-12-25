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
//! its effect index (for an act that lowers together with the choice it acts
//! on, the prefix ends before the choice, CR 608.2d), and hands the shared
//! lowering a copy whose trigger carries
//! the index in an `after` member. The `effect` hook reads the member; a trigger
//! without one (no such earlier instruction, an instruction that lowers to more
//! than one effect, a trigger inside another reflexive trigger's body) refuses
//! `shape:reflexive index`, and a condition on the trigger refuses
//! `shape:reflexive condition`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::m1_thisway::{EFFECT, Swap, body_map, with};
use super::m1_t4;
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::{announcement, body, instructions};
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

/// The `Expr::Performed` index a reflexive trigger's body reads for what the
/// instruction it follows performed (`gx-compile` `routine::reflexive::CARRIED`).
const CARRIED: i64 = 255;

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
        Ok(Some(copy)) => Some(super::m1_thisway::lowered_copy(a, &copy)),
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
    // CR 601.2c, 603.12, 107.1c: its "up to N target", fixed multi-target,
    // and "any number of target" words spread as a mode's do (`modeword::spread_mode`);
    // a reflexive trigger never announces X (`any_only: true`).
    let ann = a.get("announcement");
    let spread = ann.zip(a.get("body")).and_then(|(ann, b)| {
        crate::lower::modeword::spread_mode(ann, b, Some(m1_t4::MAX_TARGETS), true)
    });
    let (ann, bd) = match &spread {
        Some((ann, b, ..)) => (Some(ann), a.get("body").map(|_| b)),
        None => (ann, a.get("body")),
    };
    let mut targets = announcement(ann)?;
    if let Some((_, _, places, distinct, _)) = &spread {
        m1_t4::mark(&mut targets, places)?;
        m1_t4::apply_distinct(&mut targets, distinct, 0);
    }
    let since = crate::fields::mark();
    let body = body(bd, targets)?;
    // The spread copy lowered in the body's place: what it read is the body's (#3536).
    if let (Some(orig), Some((_, b, ..))) = (a.get("body"), &spread) {
        crate::fields::read_rewritten(since, orig, b);
    }
    Ok(Effect::Reflexive {
        after,
        body: Box::new(body),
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
    let r = args(op).get("performed").and_then(Value::int);
    let i = index(ins, j, r)?;
    let op = with(op, "args", with(args(op), AFTER, Value::Int(i)));
    // CR 608.2c, 107.1b: "that much" in the trigger's body reads what the
    // payment it follows paid (`Expr::Performed(i)`, the payment's index).
    let op = match r {
        // The same of "that many" cards a pick discarded (CR 603.12, 701.9b).
        // CR 706.4: and "the result" of the die it follows.
        Some(r) if paid(ins, j, r) || picked(ins, j, r) || rolled(ins, j, r) => with(&op, "args", with(args(&op), "body", marked(args(&op).get("body"), r))),
        _ => op,
    };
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
    // CR 608.2d: the act of a chosen set lowers together with its choice, so
    // the prefix ends before the choice, never between the two.
    let from = if chose(ins, at) { at - 1 } else { at };
    let before = instructions(&ins[..from])?.len();
    let through = instructions(&ins[..=at])?.len();
    if through != before + 1 {
        return Err(shape("reflexive index"));
    }
    i64::try_from(before).map_err(|_| shape("reflexive index"))
}

/// Whether the instruction `ins[at]` acts on the set the instruction right
/// before it chose (`ChooseObjects`, then an operation on `Selected` of it).
pub(super) fn chose(ins: &[Value], at: usize) -> bool {
    let Some(prev) = at.checked_sub(1).map(|i| &ins[i]) else {
        return false;
    };
    let result = |x: &Value| args(x).get("result").and_then(Value::int);
    let op = |x: &Value| args(x).get("operation").cloned().unwrap_or(Value::Null);
    kind(prev) == Some("Effect")
        && kind(&op(prev)) == Some("ChooseObjects")
        && result(prev).is_some_and(|c| reads_selected(&op(&ins[at]), c))
}

/// Whether `v` holds `Selected(c)`.
fn reads_selected(v: &Value, c: i64) -> bool {
    (kind(v) == Some("Selected") && args(v).int() == Some(c))
        || match v {
            Value::Obj(m) => m.iter().any(|(_, x)| reads_selected(x, c)),
            Value::Arr(xs) => xs.iter().any(|x| reads_selected(x, c)),
            _ => false,
        }
}

/// Whether the instruction before `j` whose `result` is `r` is a payment.
fn paid(ins: &[Value], j: usize, r: i64) -> bool {
    ins[..j]
        .iter()
        .find(|x| kind(x) == Some("Effect") && args(x).get("result").and_then(Value::int) == Some(r))
        .is_some_and(|x| {
            matches!(
                kind(args(x).get("operation").unwrap_or(&Value::Null)),
                Some("PayCost" | "PayAnyAmount")
            )
        })
}

/// Whether the instruction before `j` whose `result` is `r` discards the cards the one before
/// it picked (`super::picked_discard`).
fn picked(ins: &[Value], j: usize, r: i64) -> bool {
    ins[..j].iter().enumerate().any(|(at, x)| {
        kind(x) == Some("Effect")
            && args(x).get("result").and_then(Value::int) == Some(r)
            && kind(args(x).get("operation").unwrap_or(&Value::Null)) == Some("DiscardObjects")
            && chose(ins, at)
    })
}

/// Whether the instruction before `j` whose `result` is `r` rolls a die (CR 706.1a).
fn rolled(ins: &[Value], j: usize, r: i64) -> bool {
    ins[..j]
        .iter()
        .any(|x| super::dice::roll(x).is_some_and(|(.., of)| of == Some(r)))
}

/// Whether `v` is the result of the die `r` rolled, or counts the objects result `r` moved, as
/// they were before it.
fn counts(v: &Value, r: i64) -> bool {
    let t = args(v);
    if kind(v) == Some("DieResult") {
        return t.int() == Some(r);
    }
    kind(v) == Some("CountObjects")
        && kind(t) == Some("Transition")
        && args(t).get("phase").and_then(Value::str) == Some("Before")
        && args(t).get("result").and_then(Value::int) == Some(r)
}

/// `v` with each `Performed` node naming result `r`, and each count of the objects it moved,
/// marked [`CARRIED`].
fn marked(v: Option<&Value>, r: i64) -> Value {
    match v {
        Some(Value::Obj(m)) => {
            let node = Value::Obj(m.clone());
            if counts(&node, r) {
                return Value::Obj(vec![
                    ("kind".into(), Value::Str("Performed".into())),
                    ("args".into(), Value::Int(r)),
                    (EFFECT.into(), Value::Int(CARRIED)),
                ]);
            }
            let hit = kind(&node) == Some("Performed") && args(&node).int() == Some(r);
            let out = m.iter().map(|(k, x)| (k.clone(), marked(Some(x), r))).collect();
            let out = Value::Obj(out);
            if hit { with(&out, EFFECT, Value::Int(CARRIED)) } else { out }
        }
        Some(Value::Arr(xs)) => Value::Arr(xs.iter().map(|x| marked(Some(x), r)).collect()),
        Some(x) => x.clone(),
        None => Value::Null,
    }
}
