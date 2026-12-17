//! `gx-front::lower::lanes::m1_z10`: the M1Z-10 lane's lowering. "Deals X
//! damage to the player or planeswalker it's attacking" (CR 120.3, 506.3,
//! 508.1b): `DealDamage` whose recipients are `AttackedBy(Source)` lowers to
//! `Damage { to: Recipient::AttackedBy(ObjRef::Source), amount }`, the
//! recipient read from the attacker's attack target when the damage is dealt.
//!
//! `DealDamage` is lowered by the shared union expansion, which has no lane
//! hook, so the lane works at the `triggered` hook: it reads each such
//! recipient as one the shared lowering takes (the source itself, as a
//! marker), lowers the ability, and turns exactly the damage effects that
//! carried the marker into the attacked-by recipient. A body that also
//! damages its own source by that spelling refuses `shape:attacked by`, as
//! does `AttackedBy` of any object but the source.
//!
//! The `Recipients::AttackedBy` kind is exempted only inside a triggered
//! ability whose every use is the source's own damage ([`exempt`]); in a
//! spell or an activated ability it keeps the census refusal.

use super::super::{args, kind, shape};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::triggered as shared_triggered;
use gx_ir::ability::Ability;
use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::{ObjRef, ObjSet};

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[];

/// This lane's hooks: a triggered ability that damages what its source
/// attacks, and the census exemption for that one recipient.
pub const HOOKS: Hooks = Hooks {
    triggered: Some(triggered),
    exempt: Some(exempt),
    ..Hooks::NONE
};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether `v` is the source reference.
fn is_source(v: &Value) -> bool {
    kind(v) == Some("Source")
}

/// Whether `v` is the recipients `AttackedBy(Source)` of damage by the source.
fn source_attacked(op_args: &Value) -> bool {
    let r = field(op_args, "recipients");
    kind(r) == Some("AttackedBy") && is_source(args(r)) && is_source(field(op_args, "source"))
}

/// The counts of `AttackedBy` recipients in `v`: (dealt by the source to
/// what it attacks, any other).
fn count(v: &Value, ok: &mut usize, bad: &mut usize) {
    match v {
        Value::Arr(xs) => xs.iter().for_each(|x| count(x, ok, bad)),
        Value::Obj(m) => {
            if kind(v) == Some("DealDamage") {
                if source_attacked(args(v)) {
                    *ok += 1;
                } else if kind(field(args(v), "recipients")) == Some("AttackedBy") {
                    *bad += 1;
                }
            }
            m.iter().for_each(|(_, x)| count(x, ok, bad));
        }
        _ => {}
    }
}

/// The number of `AttackedBy` kinds in `v`, wherever they stand.
fn mentions(v: &Value) -> usize {
    match v {
        Value::Arr(xs) => xs.iter().map(mentions).sum(),
        Value::Obj(m) => {
            usize::from(kind(v) == Some("AttackedBy"))
                + m.iter().map(|(_, x)| mentions(x)).sum::<usize>()
        }
        _ => 0,
    }
}

/// The recipients that the shared lowering takes in its place: the source.
fn marker() -> Value {
    Value::Obj(vec![
        ("kind".into(), Value::Str("Objects".into())),
        (
            "args".into(),
            Value::Obj(vec![
                ("kind".into(), Value::Str("One".into())),
                (
                    "args".into(),
                    Value::Obj(vec![("kind".into(), Value::Str("Source".into()))]),
                ),
            ]),
        ),
    ])
}

/// `v` with each `DealDamage` by the source to what it attacks read as
/// damage to the source (the marker).
fn mark(v: &Value) -> Value {
    match v {
        Value::Arr(xs) => Value::Arr(xs.iter().map(mark).collect()),
        Value::Obj(m) => {
            let marked = kind(v) == Some("DealDamage") && source_attacked(args(v));
            Value::Obj(
                m.iter()
                    .map(|(k, x)| {
                        if marked && k == "args" {
                            let swapped = Value::Obj(
                                x.obj()
                                    .unwrap_or(&[])
                                    .iter()
                                    .map(|(n, y)| {
                                        if n == "recipients" {
                                            (n.clone(), marker())
                                        } else {
                                            (n.clone(), mark(y))
                                        }
                                    })
                                    .collect(),
                            );
                            (k.clone(), swapped)
                        } else {
                            (k.clone(), mark(x))
                        }
                    })
                    .collect(),
            )
        }
        other => other.clone(),
    }
}

/// The arguments of triggered ability `a` (a presentation wrapper aside).
fn trigger_args(a: &Value) -> Option<&Value> {
    match kind(a) {
        Some("WithPresentation") => trigger_args(field(args(a), "ability")),
        Some("Triggered") => Some(args(a)),
        _ => None,
    }
}

/// Whether `a` is a triggered ability every `AttackedBy` of which is its
/// source's own damage.
fn exempt(a: &Value, k: &str) -> bool {
    if k != "Recipients::AttackedBy" {
        return false;
    }
    let Some(x) = trigger_args(a) else {
        return false;
    };
    let body = field(x, "body");
    let (mut ok, mut bad) = (0, 0);
    count(body, &mut ok, &mut bad);
    ok > 0 && bad == 0 && mentions(body) == ok
}

/// Turn each damage to the marker in `es` into damage to what the source
/// attacks; the number turned.
fn convert(es: &mut [Effect]) -> usize {
    let mut n = 0;
    for e in es {
        n += match e {
            Effect::Damage { to, .. } if *to == Recipient::Objects(ObjSet::One(ObjRef::Source)) => {
                *to = Recipient::AttackedBy(ObjRef::Source);
                1
            }
            Effect::If {
                then, otherwise, ..
            } => convert(then) + convert(otherwise),
            Effect::May(v) | Effect::MayBy(_, v) | Effect::MayOnceEachTurn(v) => convert(v),
            Effect::ChooseOne(b) => b.iter_mut().map(|v| convert(v)).sum(),
            Effect::ChooseAmong(b) | Effect::ChooseSubset(b) => b.iter_mut().map(|v| convert(v)).sum(),
            _ => 0,
        };
    }
    n
}

/// A triggered ability whose body damages what its source attacks.
fn triggered(x: &Value, ev: &Value) -> Answer<Ability> {
    let body = field(x, "body");
    let n = mentions(body);
    if n == 0 {
        return None;
    }
    let (mut ok, mut bad) = (0, 0);
    count(body, &mut ok, &mut bad);
    if bad != 0 || ok != n {
        return Some(Err(shape("attacked by")));
    }
    let x2 = Value::Obj(
        x.obj()
            .unwrap_or(&[])
            .iter()
            .map(|(k, v)| {
                if k == "body" {
                    (k.clone(), mark(v))
                } else {
                    (k.clone(), v.clone())
                }
            })
            .collect(),
    );
    Some(shared_triggered(&x2, ev).and_then(|a| match a {
        Ability::Triggered { event, mut body } => {
            if convert(&mut body.effects) != ok {
                return Err(shape("attacked by"));
            }
            Ok(Ability::Triggered { event, body })
        }
        _ => Err(shape("attacked by outside a trigger")),
    }))
}
