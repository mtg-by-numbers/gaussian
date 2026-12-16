//! `gx-front::lower::lanes::m1p_random`: looking at a random card in a
//! player's hand (CR 701.20e, 608.2c).
//!
//! Rewrites `WithSelections { steps: [Chance, Exactly|AsManyAsCan 1, Hand of
//! One(p), filter Any], action: LookAt(Prepared(b), AbilityController) }` into
//! `Effect::LookAtRandomInHand { player: p, n: 1 }`. Any other chooser, count,
//! zone, filter, constraints, step count, binding or action keeps its refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::ability as lower_ability;
use crate::lower::filter::player_ref;
use crate::lower::{args, empty, kind, shape};
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;

/// The parser kinds this lane lowers everywhere they appear: none (`exempt`).
pub const KINDS: &[&str] = &[];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    exempt: Some(exempt),
    ..Hooks::NONE
};

const OP: &str = "GxLookRandomInHand";
const EXEMPT: &[&str] = &[
    "Operation::WithSelections",
    "SelectionChooser::Chance",
    "ObjectSet::Prepared",
    "Operation::LookAt",
];

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn obj(ms: &[(&str, Value)]) -> Value {
    Value::Obj(
        ms.iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect(),
    )
}

fn count_one(c: &Value) -> bool {
    c.obj().is_some_and(|m| m.len() == 1)
        && c.get("Exactly")
            .or_else(|| c.get("AsManyAsCan"))
            .is_some_and(|n| kind(n) == Some("Constant") && args(n).int() == Some(1))
}

fn hand_of(v: &Value) -> Option<&Value> {
    let a = (kind(v) == Some("Zone")).then(|| args(v))?;
    if !matches!(field(a, "kind").str(), Some("Card" | "Any"))
        || kind(field(a, "filter")) != Some("Any")
    {
        return None;
    }
    let p = field(a, "scope").get("Players")?;
    let one = field(p, "players");
    (field(p, "zone").str() == Some("Hand") && kind(one) == Some("One")).then(|| args(one))
}

fn match_one(inst: &Value) -> Option<Value> {
    let op = (kind(inst) == Some("Effect")).then(|| field(args(inst), "operation"))?;
    let ws = (kind(op) == Some("WithSelections")).then(|| args(op))?;
    let [step] = field(ws, "steps").arr()? else {
        return None;
    };
    let binding = field(step, "binding").int()?;
    if field(step, "chooser").str() != Some("Chance")
        || !empty(step.get("constraints"))
        || !count_one(field(step, "count"))
    {
        return None;
    }
    let player = hand_of(field(step, "objects"))?;
    let act = field(ws, "action");
    let (la, objs) = (args(act), field(args(act), "objects"));
    if kind(act) != Some("LookAt")
        || kind(field(la, "player")) != Some("AbilityController")
        || kind(objs) != Some("Prepared")
        || args(objs).int() != Some(binding)
    {
        return None;
    }
    let inner = obj(&[("player", player.clone()), ("n", Value::Int(1))]);
    let syn = obj(&[("kind", Value::Str(OP.into())), ("args", inner)]);
    let a = obj(&[("result", Value::Int(0xffff_ffff)), ("operation", syn)]);
    Some(obj(&[("kind", Value::Str("Effect".into())), ("args", a)]))
}

fn map_vec(xs: &[Value], f: fn(&Value) -> Option<Value>) -> Option<Vec<Value>> {
    let mut out: Option<Vec<Value>> = None;
    for (i, x) in xs.iter().enumerate() {
        if let Some(new) = f(x) {
            out.get_or_insert_with(|| xs.to_vec())[i] = new;
        }
    }
    out
}

fn walk(v: &Value) -> Option<Value> {
    match v {
        Value::Obj(m) => {
            let mut out: Option<Vec<(String, Value)>> = None;
            for (i, (k, x)) in m.iter().enumerate() {
                let inner = walk(x);
                let base = inner.as_ref().unwrap_or(x);
                let again = (k == "instructions")
                    .then(|| base.arr().and_then(|ins| map_vec(ins, match_one)))
                    .flatten()
                    .map(Value::Arr);
                if let Some(new) = again.or(inner) {
                    out.get_or_insert_with(|| m.clone())[i].1 = new;
                }
            }
            out.map(Value::Obj)
        }
        Value::Arr(xs) => map_vec(xs, walk).map(Value::Arr),
        _ => None,
    }
}

fn has_unrewritten(v: &Value, k: &str) -> bool {
    match v {
        Value::Obj(m) => {
            let hit = match k {
                "Operation::WithSelections" => kind(v) == Some("WithSelections"),
                "SelectionChooser::Chance" => {
                    v.get("chooser").and_then(Value::str) == Some("Chance")
                }
                "ObjectSet::Prepared" => kind(v) == Some("Prepared"),
                "Operation::LookAt" => kind(v) == Some("LookAt"),
                _ => false,
            };
            hit || m.iter().any(|(_, x)| has_unrewritten(x, k))
        }
        Value::Arr(xs) => xs.iter().any(|x| has_unrewritten(x, k)),
        _ => false,
    }
}

fn ability(a: &Value) -> Answer<Ability> {
    walk(a).map(|copy| lower_ability(&copy))
}

fn exempt(a: &Value, k: &str) -> bool {
    EXEMPT.contains(&k) && walk(a).is_some_and(|copy| !has_unrewritten(&copy, k))
}

fn effect(k: &str, a: &Value) -> Answer<Effect> {
    (k == OP).then(|| {
        let player = player_ref(field(a, "player"))?;
        let n = field(a, "n")
            .int()
            .and_then(|n| u8::try_from(n).ok())
            .filter(|&n| n == 1)
            .ok_or_else(|| shape("look random count"))?;
        Ok(Effect::LookAtRandomInHand { player, n })
    })
}
