//! `gx-front::lower::lanes::m1p_choose`: the M1P-19 lane's lowering, choices
//! made as an instruction resolves (CR 608.2d).
//!
//! | Instruction pair | Lowers to | CR |
//! |---|---|---|
//! | `ChooseObjects { player: you, objects: cards of your hand, count: AnyNumber }` then `DiscardObjects { Selected(r) }` | `Effect::Discard(Discard::AnyNumber)` | 701.9b, 608.2d |
//!
//! "Discard any number of cards": the pair is one instruction of the IR, the
//! controller's choice of the cards and their discard. A later
//! `Transition { phase: Before, result: r }` of the discard ("then draw that
//! many cards") reads the cards it discarded: the [`ability`] hook hands the
//! shared lowering a copy of the ability with the pair replaced by one
//! instruction and each such reference marked with the pair's effect index,
//! which `m1_thisway`'s set hook lowers to `ObjSet::Moved` (CR 608.2c).
//! [`exempt`] accepts `Operation::ChooseObjects`, `Operation::DiscardObjects`
//! and `Count::AnyNumber` only in an ability whose every use of the kind is
//! such a pair; any other shape keeps its refusal by kind.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::m1_thisway::{body_map, with};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::{ability as lower_ability, instructions};
use crate::lower::{Refusal, args, kind};
use gx_ir::ability::Ability;
use gx_ir::discard::Discard;
use gx_ir::effect::Effect;

/// The parser kinds this lane lowers (joined to `lower::lowered`): none, the
/// pair is accepted through [`exempt`] so a lone `ChooseObjects` still refuses.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The one instruction kind a matched pair is rewritten to: never a parser
/// kind, so only this lane's [`effect`] hook answers for it.
const DISCARD_ANY: &str = "M1pDiscardAny";

/// The member a resolved `Transition` carries (`m1_thisway`'s).
const EFFECT: &str = "effect";

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// An `Effect` instruction's `(result, operation kind, operation arguments)`.
fn effect_op(inst: &Value) -> Option<(Option<i64>, &str, &Value)> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = field(a, "operation");
    Some((a.get("result").and_then(Value::int), kind(op)?, args(op)))
}

/// Whether `v` is `{"kind":"One","args":{"kind":"AbilityController"}}` or
/// the bare `AbilityController` reference.
fn controller(v: &Value) -> bool {
    match kind(v) {
        Some("AbilityController") => true,
        Some("One") => kind(args(v)) == Some("AbilityController"),
        _ => false,
    }
}

/// Whether `objects` is "cards in your hand", with no filter.
fn own_hand(objects: &Value) -> bool {
    let a = args(objects);
    let scope = field(field(a, "scope"), "Players");
    kind(objects) == Some("Zone")
        && kind(a) == Some("Card")
        && kind(field(a, "filter")) == Some("Any")
        && field(scope, "zone").str() == Some("Hand")
        && controller(field(scope, "players"))
}

/// The pair at `ins[at]` and `ins[at + 1]`: the controller chooses any number
/// of cards of their hand, then discards the choice. The discard's `result`
/// id (`-1` when it has none).
fn matched(ins: &[Value], at: usize) -> Option<i64> {
    let (Some(res), "ChooseObjects", ca) = effect_op(ins.get(at)?)? else {
        return None;
    };
    if !controller(field(ca, "player"))
        || field(ca, "count").str() != Some("AnyNumber")
        || !field(ca, "constraints")
            .arr()
            .is_some_and(<[Value]>::is_empty)
        || !own_hand(field(ca, "objects"))
    {
        return None;
    }
    let (r, "DiscardObjects", da) = effect_op(ins.get(at + 1)?)? else {
        return None;
    };
    let sel = field(da, "objects");
    (kind(sel) == Some("Selected") && args(sel).int() == Some(res)).then_some(r.unwrap_or(-1))
}

/// `ins` with its first matched pair replaced by one [`DISCARD_ANY`]
/// instruction and each later `Transition` of its discard marked with its
/// effect index. A second pair in the same body keeps its refusal by kind.
fn rewrite(ins: &[Value]) -> Result<Option<Vec<Value>>, Refusal> {
    let mut out: Vec<Value> = Vec::with_capacity(ins.len());
    let mut changed = false;
    let mut i = 0;
    while i < ins.len() {
        let Some(r) = matched(ins, i) else {
            out.push(ins[i].clone());
            i += 1;
            continue;
        };
        // The pair's effect index: what the instructions before it lower to.
        let idx = instructions(&out)?.len();
        let op = Value::Obj(vec![
            ("kind".to_owned(), Value::Str(DISCARD_ANY.to_owned())),
            ("args".to_owned(), Value::Null),
        ]);
        out.push(Value::Obj(vec![
            ("kind".to_owned(), Value::Str("Effect".to_owned())),
            (
                "args".to_owned(),
                Value::Obj(vec![
                    ("operation".to_owned(), op),
                    ("result".to_owned(), Value::Int(r)),
                ]),
            ),
        ]));
        for later in &ins[i + 2..] {
            out.push(mark(later, r, idx as i64));
        }
        changed = true;
        i = ins.len();
    }
    Ok(changed.then_some(out))
}

/// `v` with every `Transition { phase: Before, result: r }` marked with the
/// effect index `idx`, not descending into a nested body.
fn mark(v: &Value, r: i64, idx: i64) -> Value {
    if kind(v) == Some("Transition")
        && field(args(v), "phase").str() == Some("Before")
        && field(args(v), "result").int() == Some(r)
    {
        return with(v, EFFECT, Value::Int(idx));
    }
    match v {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| {
                    let x = if k == "instructions" {
                        x.clone()
                    } else {
                        mark(x, r, idx)
                    };
                    (k.clone(), x)
                })
                .collect(),
        ),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| mark(x, r, idx)).collect()),
        _ => v.clone(),
    }
}

/// An ability whose own body holds a matched pair: lowered from the
/// rewritten copy; `None` for any other.
fn ability(a: &Value) -> Answer<Ability> {
    match body_map(a, rewrite) {
        Ok(Some(copy)) => Some(lower_ability(&copy)),
        Ok(None) => None,
        Err(e) => Some(Err(e)),
    }
}

/// The rewritten pair (CR 701.9b, 608.2d).
fn effect(k: &str, _a: &Value) -> Answer<Effect> {
    (k == DISCARD_ANY).then(|| Ok(Effect::Discard(Box::new(Discard::AnyNumber))))
}

/// Whether every use of `k` in `v` sits in a matched pair.
fn only_in_pairs(v: &Value, k: &str) -> bool {
    if let Some(xs) = v.arr() {
        let mut i = 0;
        while i < xs.len() {
            if matched(xs, i).is_some() {
                i += 2;
                continue;
            }
            if !only_in_pairs(&xs[i], k) {
                return false;
            }
            i += 1;
        }
        return true;
    }
    let hit = match k {
        "Count::AnyNumber" => v.str() == Some("AnyNumber"),
        _ => k
            .strip_prefix("Operation::")
            .is_some_and(|op| kind(v) == Some(op)),
    };
    !hit && v
        .obj()
        .is_none_or(|m| m.iter().all(|(_, x)| only_in_pairs(x, k)))
}

/// Whether the kind `k` is lowered here inside ability `a` (CR 608.2d).
fn exempt(a: &Value, k: &str) -> bool {
    matches!(
        k,
        "Operation::ChooseObjects" | "Operation::DiscardObjects" | "Count::AnyNumber"
    ) && has_pair(a)
        && only_in_pairs(a, k)
}

/// Whether `v` holds a matched pair anywhere.
fn has_pair(v: &Value) -> bool {
    match v {
        Value::Arr(xs) => {
            (0..xs.len()).any(|i| matched(xs, i).is_some()) || xs.iter().any(has_pair)
        }
        Value::Obj(m) => m.iter().any(|(_, x)| has_pair(x)),
        _ => false,
    }
}
