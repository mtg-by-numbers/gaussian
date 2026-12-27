//! `gx-front::lower::lanes::subj_if`: an intervening "if" about the object of the trigger's event
//! (CR 603.4), as a death trigger that asks for a counter on the dead creature.
//!
//! | Event | Lowering |
//! |---|---|
//! | the object leaves the battlefield | the test joins the event's filter: what it was as it last existed never changes (CR 603.10a) |
//! | the same, tested against a number of another object | the same, and the body is under the test again: that number can change (CR 603.4) |
//! | a spell cast, tested for having been kicked | the same: how it was cast never changes (CR 702.33d) |
//! | any other event about one object | the same, and the body is under the test again, for it can change before the ability resolves |
//!
//! [`super::m1_z13`] asks [`split`] from its hook and lowers the ability it returns.

use super::super::{args, kind};
use super::Hooks;
use super::m1_z13::map_members;
use crate::json::Value;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[];

/// No hook of its own: [`super::m1_z13`] calls [`split`].
pub const HOOKS: Hooks = Hooks::NONE;

fn node(k: &str, a: Value) -> Value {
    Value::Obj(vec![("kind".into(), Value::Str(k.into())), ("args".into(), a)])
}

/// `f` and `g` as one filter.
fn both(f: &Value, g: &Value) -> Value {
    let mut all = match kind(f) {
        Some("AllOf") => args(f).arr().unwrap_or(&[]).to_vec(),
        _ if f.str() == Some("Any") || kind(f) == Some("Any") => Vec::new(),
        _ => vec![f.clone()],
    };
    if all.is_empty() {
        return g.clone();
    }
    all.push(g.clone());
    node("AllOf", Value::Arr(all))
}

/// The event `ev` with the test `f` of its object joined to its filter, and whether the
/// test's answer can no longer change. `None` for an event about no one object.
fn joined(ev: &Value, f: &Value) -> Option<(Value, bool)> {
    let Some([(k, a)]) = ev.obj() else {
        return None;
    };
    if k == "AnyOf" {
        let alts = a.arr()?.iter().map(|x| joined(x, f)).collect::<Option<Vec<_>>>()?;
        let fixed = alts.iter().all(|(_, x)| *x);
        let alts = Value::Arr(alts.into_iter().map(|(x, _)| x).collect());
        return Some((Value::Obj(vec![(k.clone(), alts)]), fixed));
    }
    let is = |m: &str, w: &str| a.get(m).and_then(Value::str) == Some(w);
    let (member, fixed) = match k.as_str() {
        "Object" => ("objects", is("event", "LeavesBattlefield")),
        "ZoneChange" => ("objects", is("from", "Battlefield")),
        "Player" if is("event", "EntersUnderControl") => ("objects", false),
        "Spell" if is("event", "Cast") => {
            let kicked = kind(f) == Some("State") && args(f).str() == Some("Kicked");
            ("spells", kicked)
        }
        _ => return None,
    };
    let was = a.get(member)?;
    let new = (a.obj()?.iter())
        .map(|(n, x)| (n.clone(), if n == member { both(was, f) } else { x.clone() }))
        .collect();
    Some((Value::Obj(vec![(k.clone(), Value::Obj(new))]), fixed))
}

/// The test of the triggered ability `x`, which [`split`] took from it, when it compares the
/// event's object with another object: that one can still change, so the test is made again on
/// resolution (CR 603.4, 608.2h). Scoped wrong lowering: it is read once.
pub fn against_another(x: &Value) -> Option<&Value> {
    let f = super::evsubj_ref::subject_filter(x.get("intervening_if")?)?;
    (compares(f) && !crate::toggle::on("subject-if-other-read-once")).then_some(f)
}

/// Whether the test `f` reads a number of another object.
fn compares(f: &Value) -> bool {
    match f {
        Value::Obj(m) => kind(f) == Some("ObjectProperty") || m.iter().any(|(_, x)| compares(x)),
        Value::Arr(a) => a.iter().any(compares),
        _ => false,
    }
}

/// Whether filter `o` restricts the event's object to `Source` itself:
/// `SameObject(Source)`, or an `AllOf` containing it.
fn is_self(o: &Value) -> bool {
    (kind(o) == Some("SameObject") && kind(args(o)) == Some("Source"))
        || (kind(o) == Some("AllOf")
            && args(o).arr().is_some_and(|xs| xs.iter().any(is_self)))
}

/// Whether `ev` is a single look-back event whose own subject is `Source`
/// ("when this dies / leaves the battlefield", CR 603.10a).
fn leaves_self(ev: &Value) -> bool {
    let Some([(k, a)]) = ev.obj() else {
        return false;
    };
    let is = |m: &str, w: &str| a.get(m).and_then(Value::str) == Some(w);
    let leaves = match k.as_str() {
        "Object" => is("event", "LeavesBattlefield"),
        "ZoneChange" => is("from", "Battlefield"),
        _ => false,
    };
    leaves && a.get("objects").is_some_and(is_self)
}

/// The triggered ability `x`, whose source is the object that left, with its intervening "if"
/// asked of the event's object: the same object, as it left (CR 603.10a).
fn asking_subject(x: &Value) -> Value {
    let subject = Value::Obj(vec![("kind".into(), Value::Str("EventSubject".into()))]);
    map_members(x, |k, v| match k {
        "intervening_if" => map_members(v, |k, v| match k {
            "args" => map_members(v, |k, v| match k {
                "object" => subject.clone(),
                _ => v.clone(),
            }),
            _ => v.clone(),
        }),
        _ => v.clone(),
    })
}

/// The triggered ability `x` on `ev` without its intervening "if" about the event's object, as
/// the ability's members and its event; `None` for any other "if".
pub fn split(x: &Value, ev: &Value) -> Option<(Value, Value)> {
    let test = x.get("intervening_if")?;
    let obj = (kind(test) == Some("ObjectMatches"))
        .then(|| args(test).get("object").and_then(kind))
        .flatten();
    let self_leave = obj == Some("Source") && leaves_self(ev);
    let subject = obj == Some("EventSubject") || self_leave;
    if self_leave && crate::lower::counter::some(args(test).get("filter")?) {
        return Some((asking_subject(x), ev.clone()));
    }
    // A counter of any kind has its own test of the object as it left (CR 603.10a).
    if !subject || crate::lower::counter::had_any(args(test)) {
        return None;
    }
    let f = args(test).get("filter")?;
    // How many counters of all kinds an object had is another count: it keeps its refusal.
    if counts_all_kinds(f) || (self_leave && compares(f)) {
        return None;
    }
    let (tested, fixed) = joined(ev, f)?;
    // Scoped wrong lowering (CR 603.4): the test when the event occurs is dropped.
    let drop = crate::toggle::on("subject-if-not-tested-at-event");
    let ev = if drop { ev.clone() } else { tested };
    // A comparison of the numbers of a permanent that enters is the evolve test's (CR 702.100a).
    if !fixed && super::evsubj_ref::subject_filter(test).is_some() {
        return None;
    }
    let again = !fixed;
    let _ = x.get("body"); // Read here: the copy holds it under another member's name (#3536).
    let members = (x.obj()?.iter())
        .map(|(n, v)| {
            let v = match n.as_str() {
                "intervening_if" => Value::Null,
                "body" if again => under(test, v),
                _ => v.clone(),
            };
            (n.clone(), v)
        })
        .collect();
    Some((Value::Obj(members), ev))
}

/// Whether the test `f` asks for a number of counters of no named kind.
fn counts_all_kinds(f: &Value) -> bool {
    match f {
        Value::Obj(m) => {
            (kind(f) == Some("Counters") && args(f).get("kind").is_none_or(Value::is_null))
                || m.iter().any(|(_, x)| counts_all_kinds(x))
        }
        Value::Arr(a) => a.iter().any(counts_all_kinds),
        _ => false,
    }
}

/// The body `b` under the condition `test`.
fn under(test: &Value, b: &Value) -> Value {
    let list = |v: Vec<Value>| Value::Obj(vec![("instructions".into(), Value::Arr(v))]);
    let a = Value::Obj(vec![
        ("condition".into(), test.clone()),
        ("then".into(), b.clone()),
        ("otherwise".into(), list(Vec::new())),
    ]);
    list(vec![node("If", a)])
}
