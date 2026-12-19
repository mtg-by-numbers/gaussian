//! `gx-front::lower::lanes::m1_z13`: the M1Z-13 lane's lowering. The object a
//! trigger's event is about, tested against a filter in the trigger's body
//! (CR 603.2, 608.2h): `ObjectMatches { object: EventSubject, filter }` lowers
//! to [`Cond::EventSubjectIs`], "if that land is a Plains".
//!
//! There is no condition hook, so the lane works at the `triggered` hook: it
//! reads the condition as the shared lowering's `ObjectMatches` over the
//! source (the same filter), lets the shared lowering lower the rest of the
//! ability, and turns exactly the conditions it rewrote into the event
//! subject's. The event must name one object
//! ([`evsubj::names_one_object`]: a zone change, a leave, a tap, an attack or
//! block, a cast, damage with one source or one recipient object); any other event refuses `shape:event subject
//! outside a trigger`, as does a body that also tests the source by filter
//! (the two would be confused). The `ObjectRef::EventSubject` kind is exempt
//! only inside a triggered ability whose body holds the condition; an
//! activated ability keeps the census refusal.

use super::super::{args, evsubj, flow, kind, shape};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::triggered as shared_triggered;
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::ObjRef;
use gx_ir::flow::Cond;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[];

/// This lane's hooks: a triggered ability whose body tests its event's
/// object, and the census exemption for that one kind.
pub const HOOKS: Hooks = Hooks {
    triggered: Some(triggered),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The object of an `ObjectMatches` condition `v`: `Some(true)` for the
/// event subject, `Some(false)` for the source, `None` otherwise.
fn subject_of(v: &Value) -> Option<bool> {
    if kind(v) != Some("ObjectMatches") {
        return None;
    }
    match kind(args(v).get("object").unwrap_or(&Value::Null)) {
        Some("EventSubject") => Some(true),
        Some("Source") => Some(false),
        _ => None,
    }
}

/// The counts of event-subject and source `ObjectMatches` conditions in `v`.
fn count(v: &Value, subject: &mut usize, source: &mut usize) {
    match subject_of(v) {
        Some(true) => *subject += 1,
        Some(false) => *source += 1,
        None => {}
    }
    match v {
        Value::Arr(xs) => xs.iter().for_each(|x| count(x, subject, source)),
        Value::Obj(m) => m.iter().for_each(|(_, x)| count(x, subject, source)),
        _ => {}
    }
}

/// `v` with each event-subject `ObjectMatches` read as a source one.
fn as_source(v: &Value) -> Value {
    if subject_of(v) == Some(true) {
        return map_members(v, |k, x| {
            if k == "args" {
                map_members(x, |n, y| {
                    if n == "object" {
                        Value::Obj(vec![("kind".into(), Value::Str("Source".into()))])
                    } else {
                        y.clone()
                    }
                })
            } else {
                x.clone()
            }
        });
    }
    match v {
        Value::Arr(xs) => Value::Arr(xs.iter().map(as_source).collect()),
        Value::Obj(_) => map_members(v, |_, x| as_source(x)),
        other => other.clone(),
    }
}

/// The object `v` with each member's value replaced by `f(key, value)`.
fn map_members(v: &Value, f: impl Fn(&str, &Value) -> Value) -> Value {
    Value::Obj(
        v.obj()
            .unwrap_or(&[])
            .iter()
            .map(|(k, x)| (k.clone(), f(k, x)))
            .collect(),
    )
}

/// The `Triggered` args of `a` (a presentation wrapper aside).
fn trigger_args(a: &Value) -> Option<&Value> {
    match kind(a) {
        Some("WithPresentation") => trigger_args(args(a).get("ability")?),
        Some("Triggered") => Some(args(a)),
        _ => None,
    }
}

/// Whether `v` contains a `Counters` filter node (owned by `m1_l22`).
fn has_counters(v: &Value) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(has_counters),
        Value::Obj(m) => kind(v) == Some("Counters") || m.iter().any(|(_, x)| has_counters(x)),
        _ => false,
    }
}

/// Whether `ii` is a non-counter `ObjectMatches(EventSubject, _)` on a
/// `LeavesBattlefield` trigger (CR 603.4, 603.10a).
fn is_leaves_subject_if(ii: &Value, ev: &Value) -> bool {
    subject_of(ii) == Some(true)
        && leaves_event_objects(ev).is_some()
        && args(ii).get("filter").is_some_and(|f| !has_counters(f))
}

/// The `sources` filter of a combat damage event whose subject is its source
/// (CR 510.2, 603.2).
fn combat_damage_sources(ev: &Value) -> Option<&Value> {
    let d = ev.get("Damage")?;
    (d.get("kind").and_then(Value::str) == Some("Combat")
        && d.get("subject").and_then(Value::str) == Some("Source"))
    .then(|| d.get("sources"))
    .flatten()
}

/// Whether `ii` is an `ObjectMatches(EventSubject, _)` on a combat damage
/// trigger (CR 506.7, 603.4): the creature that dealt the damage, as it
/// dealt it, so the filter conjoins onto the event's `sources`.
fn is_damage_subject_if(ii: &Value, ev: &Value) -> bool {
    subject_of(ii) == Some(true)
        && combat_damage_sources(ev).is_some()
        && args(ii).get("filter").is_some_and(|f| !has_counters(f))
}

/// Whether a triggered ability's body or leaves-battlefield intervening-if
/// tests its event subject.
fn exempt(a: &Value, k: &str) -> bool {
    if k != "ObjectRef::EventSubject" {
        return false;
    }
    let Some(t) = trigger_args(a) else {
        return false;
    };
    if let Some(ii) = t.get("intervening_if")
        && (is_leaves_subject_if(ii, t.get("event").unwrap_or(&Value::Null))
            || is_damage_subject_if(ii, t.get("event").unwrap_or(&Value::Null)))
    {
        return true;
    }
    let Some(b) = t.get("body") else {
        return false;
    };
    let (mut subject, mut source) = (0, 0);
    count(b, &mut subject, &mut source);
    subject > 0
}

/// The `objects` filter of an `Object { event: "LeavesBattlefield" }` event.
fn leaves_event_objects(ev: &Value) -> Option<&Value> {
    let obj = ev.get("Object")?;
    (obj.get("event").and_then(Value::str) == Some("LeavesBattlefield"))
        .then(|| obj.get("objects"))
        .flatten()
}

/// Turn each `Is(Source, f)` of `c` into `EventSubjectIs(f)`; the number turned.
fn convert_cond(c: &mut Cond) -> usize {
    match c {
        Cond::Is(ObjRef::Source, f) => {
            *c = Cond::EventSubjectIs(f.clone());
            1
        }
        Cond::Not(x) => convert_cond(x),
        Cond::All(v) | Cond::Any(v) => v.iter_mut().map(convert_cond).sum(),
        _ => 0,
    }
}

/// [`convert`] over the bodies of the token's triggered abilities whose event
/// names one object: the condition reads that trigger's own event (CR 603.2,
/// 608.2h), "enchanted creature attacks, ... if it's attacking you". A
/// trigger whose event names no one object keeps its source test, which the
/// caller's count then refuses.
fn convert_token(t: &mut gx_ir::tokens::CreateTokens) -> usize {
    t.face
        .abilities
        .iter_mut()
        .map(|a| match a {
            Ability::Triggered { event, body } if evsubj::names_one_object(event) => {
                convert(&mut body.effects)
            }
            _ => 0,
        })
        .sum()
}

/// [`convert_cond`] over every condition of `es`, through the nested effect
/// lists a trigger body holds.
fn convert(es: &mut [Effect]) -> usize {
    let mut n = 0;
    for e in es {
        n += match e {
            Effect::If {
                cond,
                then,
                otherwise,
            } => convert_cond(cond) + convert(then) + convert(otherwise),
            Effect::May(v) | Effect::MayBy(_, v) | Effect::MayOnceEachTurn(v) => convert(v),
            Effect::ChooseOne(b) => b.iter_mut().map(|v| convert(v)).sum(),
            Effect::ChooseAmong(b) | Effect::ChooseSubset(b) => b.iter_mut().map(|v| convert(v)).sum(),
            Effect::CreateTokens(t)
            | Effect::CreateTokenAndAttach(t)
            | Effect::CreateTokensTapped(t)
            | Effect::CreateTokensAttached(t, _, _)
            | Effect::CreateTokensSized(t, ..) => convert_token(t),
            _ => 0,
        };
    }
    n
}

/// A combat damage trigger whose intervening "if" tests the creature that dealt
/// the damage (CR 506.7, 603.4): the test conjoins onto the event's `sources`.
fn damage_subject_if(x: &Value, ev: &Value) -> Option<Result<Ability, crate::lower::Refusal>> {
    if let Some(ii) = x.get("intervening_if")
        && is_damage_subject_if(ii, ev)
        && let Some(srcs) = combat_damage_sources(ev)
        && let Some(cond_f) = args(ii).get("filter")
    {
        let merged = Value::Obj(vec![
            ("kind".into(), Value::Str("AllOf".into())),
            ("args".into(), Value::Arr(vec![srcs.clone(), cond_f.clone()])),
        ]);
        let ev2 = map_members(ev, |k, v| {
            if k == "Damage" {
                map_members(v, |dk, dv| if dk == "sources" { merged.clone() } else { dv.clone() })
            } else {
                v.clone()
            }
        });
        let x2 = map_members(x, |k, v| {
            if k == "intervening_if" { Value::Null } else { v.clone() }
        });
        return Some(shared_triggered(&x2, &ev2));
    }
    None
}

/// A triggered ability whose body tests its event's object (CR 603.2,
/// 608.2h): the shared lowering of the ability with that test read as a
/// source test, then the test turned into the event subject's. Also handles
/// a leaves-the-battlefield trigger's intervening-if testing the leaving
/// object's last-known characteristics (CR 603.4, 603.10a): those never change
/// once it has left, so the filter conjoins onto the event's `objects`.
fn triggered(x: &Value, ev: &Value) -> Answer<Ability> {
    if let Some(ii) = x.get("intervening_if")
        && is_leaves_subject_if(ii, ev)
        && let Some(ev_objs) = leaves_event_objects(ev)
        && let Some(cond_f) = args(ii).get("filter")
    {
        let merged = Value::Obj(vec![
            ("kind".into(), Value::Str("AllOf".into())),
            ("args".into(), Value::Arr(vec![ev_objs.clone(), cond_f.clone()])),
        ]);
        let ev2 = map_members(ev, |k, v| {
            if k == "Object" {
                map_members(v, |ok, ov| if ok == "objects" { merged.clone() } else { ov.clone() })
            } else {
                v.clone()
            }
        });
        let x2 = map_members(x, |k, v| {
            if k == "intervening_if" { Value::Null } else { v.clone() }
        });
        return Some(shared_triggered(&x2, &ev2));
    }
    if let Some(r) = damage_subject_if(x, ev) {
        return Some(r);
    }
    let body = x.get("body")?;
    let (mut subject, mut source) = (0, 0);
    count(body, &mut subject, &mut source);
    if subject == 0 {
        return None;
    }
    if source != 0 {
        return Some(Err(shape("event subject beside a source test")));
    }
    let x2 = map_members(x, |k, v| if k == "body" { as_source(v) } else { v.clone() });
    let since = crate::fields::mark();
    let lowered = {
        let _deferred = flow::defer_event_check();
        shared_triggered(&x2, ev)
    };
    let lowered = lowered.and_then(|a| match a {
        Ability::Triggered { event, mut body } if evsubj::names_one_object(&event) => {
            if convert(&mut body.effects) != subject {
                return Err(shape("event subject condition"));
            }
            flow::check_event(&event, &body.effects)?;
            Ok(Ability::Triggered { event, body })
        }
        _ => Err(shape("event subject outside a trigger")),
    });
    // Every test the copy read as the source's is now the event subject's, so
    // a member of `x` is read where the copy's lowering read its twin (#3536).
    if lowered.is_ok() {
        crate::fields::read_rewritten(since, x, &x2);
    }
    Some(lowered)
}
