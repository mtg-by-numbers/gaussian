//! `gx-front::lower::lanes::m1_z13`: the M1Z-13 lane's lowering. The object a
//! trigger's event is about, tested against a filter in the trigger's body
//! (CR 603.2, 608.2h): `ObjectMatches { object: EventSubject, filter }` lowers
//! to [`Cond::EventSubjectIs`], "if that land is a Plains".
//!
//! There is no condition hook, so the lane works at the `triggered` hook: it
//! reads the condition as the shared lowering's `ObjectMatches` over the
//! source (the same filter), lets the shared lowering lower the rest of the
//! ability, and turns exactly the conditions it rewrote into the event
//! subject's. The event must name one object (a `ZoneChange`, which an
//! enters event lowers to); any other event refuses `shape:event subject
//! outside a trigger`, as does a body that also tests the source by filter
//! (the two would be confused). The `ObjectRef::EventSubject` kind is exempt
//! only inside a triggered ability whose body holds the condition; an
//! activated ability keeps the census refusal.

use super::super::{args, kind, shape};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::triggered as shared_triggered;
use gx_ir::ability::{Ability, TriggerEvent};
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

/// The `body` of the triggered ability `a` (a presentation wrapper aside).
fn trigger_body(a: &Value) -> Option<&Value> {
    match kind(a) {
        Some("WithPresentation") => trigger_body(args(a).get("ability")?),
        Some("Triggered") => args(a).get("body"),
        _ => None,
    }
}

/// Whether a triggered ability's body tests its event subject.
fn exempt(a: &Value, k: &str) -> bool {
    if k != "ObjectRef::EventSubject" {
        return false;
    }
    let Some(b) = trigger_body(a) else {
        return false;
    };
    let (mut subject, mut source) = (0, 0);
    count(b, &mut subject, &mut source);
    subject > 0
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
            Effect::May(v) => convert(v),
            Effect::ChooseOne(b) => b.iter_mut().map(|v| convert(v)).sum(),
            Effect::ChooseAmong(b) => b.iter_mut().map(|v| convert(v)).sum(),
            _ => 0,
        };
    }
    n
}

/// A triggered ability whose body tests its event's object (CR 603.2,
/// 608.2h): the shared lowering of the ability with that test read as a
/// source test, then the test turned into the event subject's.
fn triggered(x: &Value, ev: &Value) -> Answer<Ability> {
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
    Some(shared_triggered(&x2, ev).and_then(|a| match a {
        Ability::Triggered {
            event: event @ TriggerEvent::ZoneChange { .. },
            mut body,
        } => {
            if convert(&mut body.effects) != subject {
                return Err(shape("event subject condition"));
            }
            Ok(Ability::Triggered { event, body })
        }
        _ => Err(shape("event subject outside a trigger")),
    }))
}
