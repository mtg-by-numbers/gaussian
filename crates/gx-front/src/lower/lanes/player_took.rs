//! `gx-front::lower::lanes::player_took`: a mandatory per-opponent payment
//! followed by an effect reading the count of opponents who could not pay
//! (CR 101.4, 118.12, 608.2c, 608.2h).
//!
//! Matches `[ForEachPlayer(OpponentsOf(You), b, [PayCost(Bound(b), optional: false, cost) -> r]), E(CountPlayers(Intersection(OpponentsOf(You), Matching(Not(PlayerTook(Bound(b), r))))))]`
//! and rewrites it to initialize a `BindValue(0, 0)` counter, increment it
//! inside the loop when `Not(PaymentChosen(0))`, and substitute `BoundValue(0)`
//! in `E`. Exempts `Condition::PlayerTook`, `PlayerSet::Intersection`, and
//! `PlayerSet::Matching` strictly inside matched abilities.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::ability as lower_ability;
use crate::lower::{args, kind};
use gx_ir::ability::Ability;

/// None globally: the kinds are [`exempt`]ed only inside a matched ability.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: the rewritten ability and its census exemption.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    exempt: Some(exempt),
    ..Hooks::NONE
};

const KINDS_OF: [&str; 3] = [
    "Condition::PlayerTook",
    "PlayerSet::Intersection",
    "PlayerSet::Matching",
];

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

pub(super) fn obj(members: &[(&str, Value)]) -> Value {
    Value::Obj(
        members
            .iter()
            .map(|(k, v)| ((*k).into(), v.clone()))
            .collect(),
    )
}

pub(super) fn node(k: &str, a: Value) -> Value {
    obj(&[("kind", Value::Str(k.into())), ("args", a)])
}

pub(super) fn set_field(v: &Value, key: &str, val: Value) -> Option<Value> {
    let m = v
        .obj()?
        .iter()
        .map(|(k, x)| (k.clone(), if k == key { val.clone() } else { x.clone() }));
    Some(Value::Obj(m.collect()))
}

fn is_opponents_of_you(v: &Value) -> bool {
    matches!(kind(v), Some("OpponentsOf" | "OthersThan"))
        && kind(args(v)) == Some("AbilityController")
}

fn is_not_took(v: &Value, res: i64) -> bool {
    if kind(v) != Some("Matching") {
        return false;
    }
    let m = args(v);
    let Some(mb) = field(m, "binding").int() else {
        return false;
    };
    let cond = field(m, "condition");
    let inner = args(cond);
    let pt = args(inner);
    kind(cond) == Some("Not")
        && kind(inner) == Some("PlayerTook")
        && kind(field(pt, "player")) == Some("Bound")
        && args(field(pt, "player")).int() == Some(mb)
        && field(pt, "result").int() == Some(res)
}

fn flatten_intersection<'a>(v: &'a Value, out: &mut Vec<&'a Value>) {
    if kind(v) == Some("Intersection")
        && let Some(xs) = args(v).arr()
    {
        xs.iter().for_each(|x| flatten_intersection(x, out));
        return;
    }
    out.push(v);
}

fn is_failed_opponents(v: &Value, res: i64) -> bool {
    if kind(v) != Some("Intersection") {
        return false;
    }
    let mut leaves = Vec::new();
    flatten_intersection(v, &mut leaves);
    let (mut opp, mut took) = (0usize, 0usize);
    for leaf in leaves {
        if is_opponents_of_you(leaf) {
            opp += 1;
        } else if is_not_took(leaf, res) {
            took += 1;
        } else {
            return false;
        }
    }
    opp >= 1 && took == 1
}

pub(super) fn has_kind(v: &Value, want: &str) -> bool {
    kind(v) == Some(want)
        || match v {
            Value::Obj(m) => m.iter().any(|(_, x)| has_kind(x, want)),
            Value::Arr(xs) => xs.iter().any(|x| has_kind(x, want)),
            _ => false,
        }
}

pub(super) fn map_json(v: &Value, f: &mut impl FnMut(&Value) -> Option<Value>) -> Value {
    if let Some(r) = f(v) {
        return r;
    }
    match v {
        Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), map_json(x, f))).collect()),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| map_json(x, f)).collect()),
        _ => v.clone(),
    }
}

pub(super) fn bind_val(id: i64, val: Value) -> Value {
    node("Effect", obj(&[("result", Value::Int(id)), ("operation", node("BindValue", obj(&[("value", val)])))]))
}

pub(super) fn if_stmt(cond: Value, then: Vec<Value>, otherwise: Vec<Value>) -> Value {
    node("If", obj(&[("condition", cond), ("then", obj(&[("instructions", Value::Arr(then))])), ("otherwise", obj(&[("instructions", Value::Arr(otherwise))]))]))
}

fn replace_count(v: &Value, res: i64, hits: &mut usize) -> Value {
    if kind(v) == Some("CountPlayers") && is_failed_opponents(args(v), res) {
        *hits += 1;
        return node("BoundValue", Value::Int(0));
    }
    match v {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| (k.clone(), replace_count(x, res, hits)))
                .collect(),
        ),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| replace_count(x, res, hits)).collect()),
        _ => v.clone(),
    }
}

fn pay_loop(inst: &Value) -> Option<(i64, &Value)> {
    let fe = (kind(inst) == Some("ForEachPlayer")).then(|| args(inst))?;
    if !field(fe, "starting_with").is_null()
        || matches!(fe.get("in_chosen_direction"), Some(Value::Bool(true)))
        || !is_opponents_of_you(field(fe, "players"))
    {
        return None;
    }
    let b = field(fe, "binding")
        .int()
        .filter(|&n| u8::try_from(n).is_ok())?;
    let [pay_inst] = field(field(fe, "body"), "instructions").arr()? else {
        return None;
    };
    let pa = (kind(pay_inst) == Some("Effect")).then(|| args(pay_inst))?;
    let res = field(pa, "result").int()?;
    let po =
        (kind(field(pa, "operation")) == Some("PayCost")).then(|| args(field(pa, "operation")))?;
    let p = field(po, "player");
    let ok = po.get("optional") == Some(&Value::Bool(false))
        && kind(p) == Some("Bound")
        && args(p).int() == Some(b);
    ok.then_some((res, pay_inst))
}

fn rewrite_pair(ins: &[Value]) -> Option<Vec<Value>> {
    let [inst0, inst1] = ins else {
        return None;
    };
    let (res, pay_inst) = pay_loop(inst0)?;
    if has_kind(inst1, "BindValue") {
        return None;
    }
    let mut hits = 0usize;
    let inst1_new = replace_count(inst1, res, &mut hits);
    if hits == 0 || has_kind(&inst1_new, "PlayerTook") {
        return None;
    }
    let bind = |val| {
        let op = node("BindValue", obj(&[("value", val)]));
        node(
            "Effect",
            obj(&[("result", Value::Int(0)), ("operation", op)]),
        )
    };
    let init = bind(node("Constant", Value::Int(0)));
    let add = node(
        "Add",
        Value::Arr(vec![
            node("BoundValue", Value::Int(0)),
            node("Constant", Value::Int(1)),
        ]),
    );
    let then_body = obj(&[("instructions", Value::Arr(vec![bind(add)]))]);
    let empty_body = obj(&[("instructions", Value::Arr(vec![]))]);
    let cond = node("Not", node("PaymentChosen", Value::Int(0)));
    let if_not_paid = node(
        "If",
        obj(&[
            ("condition", cond),
            ("then", then_body),
            ("otherwise", empty_body),
        ]),
    );
    let loop_body = obj(&[(
        "instructions",
        Value::Arr(vec![pay_inst.clone(), if_not_paid]),
    )]);
    let fe = node("ForEachPlayer", set_field(args(inst0), "body", loop_body)?);
    Some(vec![init, fe, inst1_new])
}

/// Folds a positive `PlayerTook` `Draw`/`GainLife`/`LoseLife` into `ForEachPlayer(All, [Optional])`.
fn rewrite_opt_followup(ins: &[Value]) -> Option<Vec<Value>> {
    let idx = ins.iter().position(|x| kind(x) == Some("ForEachPlayer"))?;
    let fe = args(&ins[idx]);
    if kind(field(fe, "players")) != Some("All") || !field(fe, "starting_with").is_null() || matches!(fe.get("in_chosen_direction"), Some(Value::Bool(true))) { return None; }
    let b = field(fe, "binding").int().filter(|&n| u8::try_from(n).is_ok())?;
    let [opt] = field(field(fe, "body"), "instructions").arr()? else { return None };
    let oa = (kind(opt) == Some("Optional")).then(|| args(opt))?;
    if kind(field(oa, "decider")) != Some("Bound") || args(field(oa, "decider")).int() != Some(b) { return None; }
    let opt_ins = field(field(oa, "body"), "instructions").arr()?;
    let res = (kind(opt_ins.last()?) == Some("Effect")).then(|| field(args(opt_ins.last()?), "result").int())??;
    let tail = ins.get(idx + 1..).filter(|t| !t.is_empty() && !t.iter().any(|x| has_kind(x, "BindValue")))?;
    if opt_ins.iter().any(|x| has_kind(x, "Search") || has_kind(x, "ChooseObjects")) { return None; }
    let ea = (kind(&tail[0]) == Some("Effect")).then(|| args(&tail[0]))?;
    let (op, ok) = (field(ea, "operation"), kind(field(ea, "operation")).filter(|k| matches!(*k, "Draw" | "GainLife" | "LoseLife"))?);
    let m = (kind(field(args(op), "players")) == Some("Matching")).then(|| args(field(args(op), "players")))?;
    let pt = (kind(field(m, "condition")) == Some("PlayerTook")).then(|| args(field(m, "condition")))?;
    if kind(field(pt, "player")) != Some("Bound") || args(field(pt, "player")).int() != field(m, "binding").int() || field(pt, "result").int() != Some(res) { return None; }
    let mut new_opt = opt_ins.to_vec();
    new_opt.push(node("Effect", set_field(ea, "operation", node(ok, set_field(args(op), "players", node("One", node("Bound", Value::Int(b))))?))?));
    let mut out = ins[..idx].to_vec();
    out.push(node("ForEachPlayer", set_field(fe, "body", obj(&[("instructions", Value::Arr(vec![node("Optional", set_field(oa, "body", obj(&[("instructions", Value::Arr(new_opt))]))?)]))]))?));
    out.extend_from_slice(&tail[1..]);
    (!out.iter().any(|x| has_kind(x, "PlayerTook"))).then_some(out)
}

fn rewrite(a: &Value) -> Option<Value> {
    if kind(a) == Some("WithPresentation") {
        let inner = rewrite(field(args(a), "ability"))?;
        return Some(node(
            "WithPresentation",
            set_field(args(a), "ability", inner)?,
        ));
    }
    let k = kind(a).filter(|k| matches!(*k, "Triggered" | "Activated" | "Spell"))?;
    let ins = field(field(args(a), "body"), "instructions").arr()?;
    let body = obj(&[("instructions", Value::Arr(rewrite_pair(ins).or_else(|| rewrite_opt_followup(ins))?))]);
    let out = node(k, set_field(args(a), "body", body)?);
    (!has_kind(&out, "PlayerTook")).then_some(out)
}

fn ability(a: &Value) -> Answer<Ability> {
    let copy = rewrite(a)?;
    let since = crate::fields::mark();
    let lowered = lower_ability(&copy);
    // #3536: the reader's count of opponents who did not pay is the copy's
    // bound counter: the members the rewrite replaced and the lowering read are read.
    if lowered.is_ok() {
        crate::fields::read_rewritten(since, a, &copy);
        if let (Some(old), Some(new)) = (reader(a), reader(&copy)) {
            crate::fields::read_rewritten(since, old, new);
        }
    }
    Some(lowered)
}

/// The last instruction of ability `a`'s own body: the reader [`rewrite_pair`] rewrites.
fn reader(a: &Value) -> Option<&Value> {
    if kind(a) == Some("WithPresentation") {
        return reader(field(args(a), "ability"));
    }
    field(field(args(a), "body"), "instructions").arr()?.last()
}

fn exempt(a: &Value, k: &str) -> bool {
    KINDS_OF.contains(&k) && rewrite(a).is_some()
}
