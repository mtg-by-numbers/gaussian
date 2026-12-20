//! `gx-front::lower::lanes::choose_card_type`: a card type chosen from a fixed
//! list on resolution (CR 608.2d, 205.2a).
//!
//! Rewrites an unread `ChooseValue { kind: CardType, choosers: One(AbilityController),
//! count: Exactly 1, options: [Vocabulary(CardType/T1), ...] }` (`2..=8` distinct
//! card types) and the trailing instructions naming `Chosen(CardType)` into
//! `Effect::ChooseAmong` (one arm per type). `m1p_look` precedes this lane in
//! `lanes/ORDER`, so a trailing reveal-and-arrange chain becomes `GxLookArrange`
//! before this lane splits the choice into arms.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::{ability as lower_ability, instructions};
use crate::lower::filter::card_type;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::{ability::Ability, effect::Effect};

pub const KINDS: &[&str] = &[];
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    exempt: Some(exempt),
    ..Hooks::NONE
};

const OP: &str = "GxChooseCardType";
const UNUSED: u64 = 0x8000_0000;
const OPTION_MAX: usize = 8;

fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn obj(xs: [(&str, Value); 2]) -> Value {
    Value::Obj(xs.into_iter().map(|(k, v)| (k.into(), v)).collect())
}

fn card_type_choice(inst: &Value) -> Option<Vec<&str>> {
    let a = (kind(inst) == Some("Effect")).then(|| args(inst))?;
    let (op, r) = (at(a, "operation"), at(a, "result"));
    let u = r
        .uint()
        .or_else(|| r.int().and_then(|i| u64::try_from(i).ok()));
    if kind(op) != Some("ChooseValue") || !u.is_some_and(|r| r >= UNUSED) {
        return None;
    }
    let (o, t) = (args(op), at(args(op), "terms"));
    let (ch, ex) = (at(o, "choosers"), at(at(t, "count"), "Exactly"));
    let plain = ["except", "ordered", "random", "secret", "unchosen"]
        .iter()
        .all(|k| {
            matches!(at(t, k), Value::Null | Value::Bool(false))
                || at(t, k).arr().is_some_and(<[Value]>::is_empty)
        });
    if at(o, "kind").str() != Some("CardType")
        || kind(ch) != Some("One")
        || kind(args(ch)) != Some("AbilityController")
        || kind(ex) != Some("Constant")
        || args(ex).int() != Some(1)
        || !plain
    {
        return None;
    }
    let opts = at(t, "options").arr()?;
    if !(2..=OPTION_MAX).contains(&opts.len()) {
        return None;
    }
    let mut types = Vec::with_capacity(opts.len());
    for opt in opts {
        let oa = (kind(opt) == Some("Vocabulary")).then(|| args(opt))?;
        let f = (at(oa, "family").str() == Some("CardType")).then(|| at(oa, "form").str())??;
        if card_type(f).is_err() || types.contains(&f) {
            return None;
        }
        types.push(f);
    }
    Some(types)
}

fn reads(v: &Value, ct: &mut bool, other: &mut bool) {
    match v {
        Value::Arr(xs) => xs.iter().for_each(|x| reads(x, ct, other)),
        Value::Obj(kv) => {
            match kind(v) {
                Some("Chosen") if args(v).str() == Some("CardType") => *ct = true,
                Some("Chosen" | "ChooseValue") => *other = true,
                Some("Vocabulary") if at(args(v), "family").str() == Some("CardType") => {
                    *other = true
                }
                _ => {}
            }
            kv.iter().for_each(|(_, x)| reads(x, ct, other));
        }
        _ => {}
    }
}

fn subst(v: &Value, ct: &str) -> Value {
    match v {
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| subst(x, ct)).collect()),
        Value::Obj(_) if kind(v) == Some("Chosen") && args(v).str() == Some("CardType") => obj([
            ("args", Value::Str(ct.into())),
            ("kind", Value::Str("CardType".into())),
        ]),
        Value::Obj(kv) => Value::Obj(kv.iter().map(|(k, x)| (k.clone(), subst(x, ct))).collect()),
        x => x.clone(),
    }
}

fn matched(ins: &[Value], at: usize) -> Option<(usize, Vec<&str>)> {
    let types = card_type_choice(ins.get(at)?)?;
    let mut last = None;
    for (i, x) in ins.iter().enumerate().skip(at + 1) {
        let (mut ct, mut other) = (false, false);
        reads(x, &mut ct, &mut other);
        if other {
            return None;
        }
        if ct {
            last = Some(i);
        }
    }
    last.map(|j| (j - at + 1, types))
}

fn rewrite(ins: &[Value]) -> Option<Vec<Value>> {
    let (mut out, mut found, mut i) = (Vec::with_capacity(ins.len()), false, 0);
    while i < ins.len() {
        if let Some((used, types)) = matched(ins, i) {
            let rest = &ins[i + 1..i + used];
            let arms = types
                .into_iter()
                .map(|ct| Value::Arr(rest.iter().map(|x| subst(x, ct)).collect()))
                .collect();
            let op = obj([("kind", Value::Str(OP.into())), ("args", Value::Arr(arms))]);
            let a = obj([("result", Value::Int(0xffff_ffff)), ("operation", op)]);
            out.push(obj([("kind", Value::Str("Effect".into())), ("args", a)]));
            (found, i) = (true, i + used);
        } else {
            out.push(ins[i].clone());
            i += 1;
        }
    }
    found.then_some(out)
}

fn walk(v: &Value) -> Option<Value> {
    match v {
        Value::Obj(m) => {
            let (mut out, mut changed) = (m.clone(), false);
            for (k, x) in &mut out {
                let inner = walk(x);
                let base = inner.as_ref().unwrap_or(x);
                let again = (k == "instructions")
                    .then(|| base.arr().and_then(rewrite))
                    .flatten();
                if let Some(new) = again.map(Value::Arr).or(inner) {
                    (*x, changed) = (new, true);
                }
            }
            changed.then_some(Value::Obj(out))
        }
        Value::Arr(xs) => {
            let (mut out, mut changed) = (xs.clone(), false);
            for x in &mut out {
                if let Some(new) = walk(x) {
                    (*x, changed) = (new, true);
                }
            }
            changed.then_some(Value::Arr(out))
        }
        _ => None,
    }
}

fn ability(a: &Value) -> Answer<Ability> {
    let copy = walk(a)?;
    let since = crate::fields::mark();
    let lowered = lower_ability(&copy);
    if lowered.is_ok() {
        credit(since, a, &copy);
    }
    Some(lowered)
}

/// The value of member `k` of `v`, found without a read (`Value::get` credits).
fn raw<'a>(v: &'a Value, k: &str) -> Option<&'a Value> {
    v.obj()?.iter().find(|(n, _)| n == k).map(|(_, x)| x)
}

/// Each choice [`rewrite`] takes under `v`, in order: its instructions and where
/// the choice and its trailing instructions sit.
fn sites<'a>(v: &'a Value, out: &mut Vec<(&'a [Value], usize, usize)>) {
    match v {
        Value::Obj(m) => {
            for (k, x) in m {
                match (k.as_str(), x.arr()) {
                    ("instructions", Some(ins)) => {
                        let mut i = 0;
                        while i < ins.len() {
                            if let Some((used, _)) = matched(ins, i) {
                                out.push((ins, i, used));
                                i += used;
                            } else {
                                sites(&ins[i], out);
                                i += 1;
                            }
                        }
                    }
                    _ => sites(x, out),
                }
            }
        }
        Value::Arr(xs) => xs.iter().for_each(|x| sites(x, out)),
        _ => {}
    }
}

/// The arms of each `GxChooseCardType` under the copy `v`, in order.
fn arms<'a>(v: &'a Value, out: &mut Vec<&'a [Value]>) {
    let op = raw(v, "args").and_then(|a| raw(a, "operation"));
    if let Some(op) = op.filter(|o| raw(o, "kind").and_then(Value::str) == Some(OP)) {
        out.push(raw(op, "args").and_then(Value::arr).unwrap_or(&[]));
        return;
    }
    match v {
        Value::Obj(m) => m.iter().for_each(|(_, x)| arms(x, out)),
        Value::Arr(xs) => xs.iter().for_each(|x| arms(x, out)),
        _ => {}
    }
}

/// #3536: what lowering an arm read is the original trailing instructions',
/// each arm being them with the chosen type named (CR 608.2d); with a choice
/// nested in another's trailing instructions nothing is credited.
fn credit(since: crate::fields::Mark, a: &Value, copy: &Value) {
    let (mut found, mut made) = (Vec::new(), Vec::new());
    sites(a, &mut found);
    arms(copy, &mut made);
    if found.len() != made.len() {
        return;
    }
    for ((ins, i, used), each) in found.into_iter().zip(made) {
        for arm in each.iter().filter_map(Value::arr) {
            for (o, c) in ins[i + 1..i + used].iter().zip(arm) {
                crate::fields::read_rewritten(since, o, c);
            }
        }
    }
}

fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k != OP {
        return None;
    }
    let bad = || shape("choose card type");
    let res: Result<Vec<_>, Refusal> = a.arr().ok_or_else(bad).and_then(|arms| {
        arms.iter()
            .map(|arm| instructions(arm.arr().ok_or_else(bad)?))
            .collect()
    });
    Some(res.map(Effect::ChooseAmong))
}

fn exempt(a: &Value, k: &str) -> bool {
    let ok = matches!(k, "ValueKind::CardType" | "Operation::ChooseValue")
        || k.strip_prefix("Operand::Vocabulary[CardType/")
            .and_then(|s| s.strip_suffix(']'))
            .is_some_and(|t| card_type(t).is_ok());
    ok && walk(a).is_some_and(|w| {
        let (mut ct, mut other) = (false, false);
        reads(&w, &mut ct, &mut other);
        !ct && !other
    })
}
