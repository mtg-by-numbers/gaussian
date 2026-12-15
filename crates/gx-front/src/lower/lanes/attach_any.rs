//! `gx-front::lower::lanes::attach_any`: "choose a [permanent]. Attach any number of [things] to
//! it" (CR 701.3a, 608.2d).
//!
//! | Instructions | Lowers to |
//! |---|---|
//! | `PayCost(PlayerAction(ChooseObjects(you, one, battlefield set)))`, then `If(PaymentChosen)` of `AttachChosen(you, any number of a battlefield set, the choice)` and nothing otherwise | `KeywordAct::AttachAnyToChosen { what, player, host }` |
//!
//! The parser spells "choose a Dwarf you control" as a payment the player makes by choosing, and
//! the attach as a step that runs when it was made; with no Dwarf nothing is chosen and nothing is
//! attached, which is the one pick list the effect poses. A chain is found in an ability's
//! instruction lists at any depth by rewriting a copy (as `m1p_look` does): the pair becomes one
//! operation of this lane's own, `GxAttachAny`, which the `effect` hook lowers. The kinds of the
//! pair are exempted only inside an ability holding it. Any other shape keeps its refusals.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::ability as lower_ability;
use crate::lower::filter::{player_ref, set};
use crate::lower::{args, empty, kind, shape};
use gx_ir::ability::Ability;
use gx_ir::effect::{Effect, KeywordAct};
use gx_ir::filter::{ObjSet, Zone};

/// The parser kinds this lane lowers everywhere: none (the pair lowers only as a chain).
pub const KINDS: &[&str] = &[];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The synthetic operation a matched pair becomes.
const OP: &str = "GxAttachAny";

/// The kinds a matched pair is exempted for.
const KINDS_OF: [&str; 4] = [
    "Count::AnyNumber",
    "CostPart::PlayerAction",
    "Operation::ChooseObjects",
    "Operation::AttachChosen",
];

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn obj(members: Vec<(&str, Value)>) -> Value {
    Value::Obj(members.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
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

fn is_you(v: &Value) -> bool {
    kind(v) == Some("AbilityController")
}

fn one_you(v: &Value) -> bool {
    kind(v) == Some("One") && is_you(args(v))
}

/// The pair at `ins[at]`: the chosen host's set and the attached things' set.
fn matched(ins: &[Value], at: usize) -> Option<(&Value, &Value)> {
    let (Some(res), "PayCost", pay) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let cost = field(field(pay, "cost"), "parts").arr()?;
    let [part] = cost else { return None };
    let act = part.get("PlayerAction")?;
    let [choose] = field(field(act, "body"), "instructions").arr()? else {
        return None;
    };
    let (Some(chosen), "ChooseObjects", ch) = effect_op(choose)? else {
        return None;
    };
    let one = field(ch, "count").get("AsManyAsCan").map(|c| args(c).int());
    let host = field(ch, "objects");
    if !matches!(field(pay, "optional"), Value::Bool(false))
        || !is_you(field(pay, "player"))
        || !is_you(field(act, "player"))
        || !is_you(field(ch, "player"))
        || !empty(ch.get("constraints"))
        || one != Some(Some(1))
        || kind(host) != Some("Zone")
    {
        return None;
    }
    let iff = ins.get(at + 1)?;
    if kind(iff) != Some("If") {
        return None;
    }
    let ia = args(iff);
    let cond = field(ia, "condition");
    if kind(cond) != Some("PaymentChosen")
        || args(cond).int() != Some(res)
        || !empty(field(ia, "otherwise").get("instructions"))
    {
        return None;
    }
    let [att] = field(field(ia, "then"), "instructions").arr()? else {
        return None;
    };
    let (_, "AttachChosen", aa) = effect_op(att)? else {
        return None;
    };
    let hosts = field(aa, "hosts");
    let r = args(args(hosts));
    let things = field(aa, "attachments");
    (one_you(field(aa, "actor"))
        && field(aa, "count").str() == Some("AnyNumber")
        && kind(hosts) == Some("One")
        && kind(args(hosts)) == Some("Result")
        && field(r, "result").int() == Some(chosen)
        && field(r, "index").int() == Some(0)
        && kind(things) == Some("Zone"))
    .then_some((host, things))
}

/// An instruction array with its matched pairs replaced; `None` when none matched.
fn rewrite(ins: &[Value]) -> Option<Vec<Value>> {
    let mut out = Vec::with_capacity(ins.len());
    let mut found = false;
    let mut i = 0;
    while i < ins.len() {
        if let Some((host, things)) = matched(ins, i) {
            let op = obj(vec![
                ("kind", Value::Str(OP.into())),
                (
                    "args",
                    obj(vec![("host", host.clone()), ("what", things.clone())]),
                ),
            ]);
            let a = obj(vec![("result", Value::Int(0xffff_ffff)), ("operation", op)]);
            out.push(obj(vec![("kind", Value::Str("Effect".into())), ("args", a)]));
            found = true;
            i += 2;
        } else {
            out.push(ins[i].clone());
            i += 1;
        }
    }
    found.then_some(out)
}

/// `v` with every `instructions` array (at any depth) rewritten; `None` when nothing matched.
fn walk(v: &Value) -> Option<Value> {
    match v {
        Value::Obj(m) => {
            let mut out = m.clone();
            let mut changed = false;
            for (k, x) in &mut out {
                let inner = walk(x);
                let base = inner.as_ref().unwrap_or(x);
                let again = (k == "instructions")
                    .then(|| base.arr())
                    .flatten()
                    .and_then(rewrite);
                if let Some(new) = again {
                    *x = Value::Arr(new);
                    changed = true;
                } else if let Some(new) = inner {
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
                if let Some(new) = walk(x) {
                    *x = new;
                    changed = true;
                }
            }
            changed.then_some(Value::Arr(out))
        }
        _ => None,
    }
}

/// An ability holding the pair, lowered from a copy with the synthetic operation; `None` else.
fn ability(a: &Value) -> Answer<Ability> {
    Some(lower_ability(&walk(a)?))
}

/// Whether kind `k` inside ability `a` is lowered by a pair this lane matched there.
fn exempt(a: &Value, k: &str) -> bool {
    KINDS_OF.contains(&k) && walk(a).is_some()
}

/// The synthetic operation's `KeywordAct::AttachAnyToChosen`.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k != OP {
        return None;
    }
    Some((|| {
        let battlefield = |s: ObjSet| {
            matches!(
                s,
                ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    ..
                }
            )
            .then_some(s)
            .ok_or_else(|| shape("attach any set"))
        };
        let host = battlefield(set(field(a, "host"))?)?;
        let what = battlefield(set(field(a, "what"))?)?;
        let player = player_ref(&obj(vec![("kind", Value::Str("AbilityController".into()))]))?;
        Ok(Effect::KeywordAct(Box::new(KeywordAct::AttachAnyToChosen { what, player, host })))
    })())
}
