//! `gx-front::lower::lanes::selected_may`: an optional move of the card a
//! search found, as a choice among any number of it (CR 608.2d, 701.23a).
//!
//! | Instruction | Lowers to |
//! |---|---|
//! | `WithSelections { steps: [you choose any number of Selected(b)], action: Move(Prepared(b), to) }` after a `Search` of up to one card into result `b` | `Optional { you }` of `Move(Selected(b), to)` |
//!
//! Choosing any number of a set of at most one card is the one yes-or-no
//! question, so the pair is the controller's `Optional` over the move of what the
//! search found (CR 608.2d); the cards not chosen stay where they are for the
//! instructions that follow. A chain is found in an ability's instruction
//! lists at any depth by rewriting a copy (as `attach_any` does), and its kinds
//! are exempted only inside an ability holding one. Any other chooser, count,
//! constraint, action or binding keeps its refusals.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::ability as lower_ability;
use crate::lower::{args, empty, kind};
use gx_ir::ability::Ability;

/// The parser kinds this lane lowers everywhere: none (the chain only).
pub const KINDS: &[&str] = &[];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The kinds a matched chain is exempted for.
const KINDS_OF: [&str; 4] = [
    "Count::AnyNumber",
    "Operation::WithSelections",
    "ObjectSet::Prepared",
    "SelectionChooser::Players",
];

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn obj(members: Vec<(&str, Value)>) -> Value {
    Value::Obj(members.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}

fn node(k: &str, a: Value) -> Value {
    obj(vec![("kind", Value::Str(k.into())), ("args", a)])
}

/// `(result, operation kind, operation arguments)` of an `Effect` instruction.
fn effect_op(inst: &Value) -> Option<(Option<i64>, &str, &Value)> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = field(a, "operation");
    Some((a.get("result").and_then(Value::int), kind(op)?, args(op)))
}

/// The result a `Search` of up to one card writes, if `inst` is one.
fn search_of_one(inst: &Value) -> Option<i64> {
    let (Some(r), "Search", s) = effect_op(inst)? else {
        return None;
    };
    let [choice] = field(s, "choices").arr()? else {
        return None;
    };
    let up_to = field(choice, "count").get("UpTo")?;
    (kind(up_to) == Some("Constant") && args(up_to).int() == Some(1)).then_some(r)
}

/// The `Optional` an instruction `inst` that is the chain stands for, given the
/// results `ones` of searches of at most one card.
fn matched(inst: &Value, ones: &[i64]) -> Option<Value> {
    let (res, "WithSelections", ws) = effect_op(inst)? else {
        return None;
    };
    let [step] = field(ws, "steps").arr()? else {
        return None;
    };
    let b = field(step, "binding").int().filter(|b| ones.contains(b))?;
    let chooser = field(step, "chooser").get("Players")?;
    let objs = field(step, "objects");
    if kind(chooser) != Some("One")
        || kind(args(chooser)) != Some("AbilityController")
        || !empty(step.get("constraints"))
        || field(step, "count").str() != Some("AnyNumber")
        || kind(objs) != Some("Selected")
        || args(objs).int() != Some(b)
    {
        return None;
    }
    let act = field(ws, "action");
    let (m, prepared) = (args(act), field(args(act), "objects"));
    if kind(act) != Some("Move")
        || kind(prepared) != Some("Prepared")
        || args(prepared).int() != Some(b)
        || !empty(m.get("qualifiers"))
    {
        return None;
    }
    let mv = obj(vec![
        ("objects", node("Selected", Value::Int(b))),
        ("destination", field(m, "destination").clone()),
        ("qualifiers", Value::Arr(vec![])),
    ]);
    let inner = obj(vec![
        ("result", res.map_or(Value::Null, Value::Int)),
        ("operation", node("Move", mv)),
    ]);
    let step = node("Effect", inner);
    // Wrong compile (rule-wide scenario mutant `MayForced`, CR 608.2d): never asked.
    if crate::toggle::on("split-found-choice-skipped") {
        return Some(step);
    }
    let body = obj(vec![("instructions", Value::Arr(vec![step]))]);
    let optional = obj(vec![
        ("decider", node("AbilityController", Value::Null)),
        ("body", body),
    ]);
    Some(node("Optional", optional))
}

/// `v` with every chain rewritten, at any depth; `ones` are the results of
/// searches of at most one card in the lists around it. `None` when nothing
/// matched.
fn walk(v: &Value, ones: &[i64]) -> Option<Value> {
    match v {
        Value::Obj(m) => {
            let mut out = m.clone();
            let mut changed = false;
            for (k, x) in &mut out {
                let new = if k == "instructions" {
                    x.arr().and_then(|ins| list(ins, ones))
                } else {
                    walk(x, ones)
                };
                if let Some(new) = new {
                    *x = new;
                    changed = true;
                }
            }
            changed.then_some(Value::Obj(out))
        }
        Value::Arr(xs) => {
            let mut out = xs.clone();
            let mut changed = false;
            for x in &mut out {
                if let Some(new) = walk(x, ones) {
                    *x = new;
                    changed = true;
                }
            }
            changed.then_some(Value::Arr(out))
        }
        _ => None,
    }
}

/// An instruction list with its chains rewritten.
fn list(ins: &[Value], outer: &[i64]) -> Option<Value> {
    let mut ones = outer.to_vec();
    ones.extend(ins.iter().filter_map(search_of_one));
    let mut changed = false;
    let out = ins
        .iter()
        .map(|i| {
            let new = matched(i, &ones).or_else(|| walk(i, &ones));
            changed |= new.is_some();
            new.unwrap_or_else(|| i.clone())
        })
        .collect();
    changed.then_some(Value::Arr(out))
}

/// An ability holding the chain, lowered from a copy; `None` else.
fn ability(a: &Value) -> Answer<Ability> {
    Some(lower_ability(&walk(a, &[])?))
}

/// Whether kind `k` inside ability `a` is lowered by a chain this lane matched there.
fn exempt(a: &Value, k: &str) -> bool {
    KINDS_OF.contains(&k) && walk(a, &[]).is_some()
}
