//! `gx-front::lower::lanes::blocking`: the abilities about the creatures blocking an object
//! (CR 509.1g) that the engine cannot answer yet.
//!
//! The filter reads the pairs of the combat table. An attacker that has left the battlefield is
//! out of all of them (CR 506.4), and what blocked it as it last existed (CR 608.2h) is not
//! kept. An opponent can remove the attacker while the ability waits, so an ability that targets
//! or acts on the creatures blocking its source, or the object of its event, is refused by name;
//! so is one that always acts after the attacker left, and a trigger whose event is about such a
//! creature. What stays has no one to miss: a bonus or counters for the attacker itself (it is
//! gone too), an effect that lasts only while its source is controlled (CR 611.2b), a spell
//! whose target is the attacker (CR 608.2b), and a static ability.
//! [`super::super::ability`] asks [`refused`] of every ability.

use super::super::{args, kind, shape};
use super::Hooks;
use crate::lower::Refusal;
use crate::json::Value;

/// No hook of its own: [`super::super::ability`] calls [`refused`].
pub const HOOKS: Hooks = Hooks::NONE;

/// Whether `f` holds for `v` or a value inside it.
fn any(v: &Value, f: &mut dyn FnMut(&Value) -> bool) -> bool {
    f(v) || match v {
        Value::Obj(m) => m.iter().any(|(_, x)| any(x, f)),
        Value::Arr(a) => a.iter().any(|x| any(x, f)),
        _ => false,
    }
}

fn reads(v: &Value) -> bool {
    any(v, &mut |x| kind(x) == Some("BlockingObject"))
}

/// What takes an object off the battlefield, as an instruction's kind or a cost part's key.
const MOVES: [&str; 4] = ["Sacrifice", "Destroy", "Move", "Exile"];

/// The body of `v` when `v` is a `k`: `{"kind": k, "args": body}` or `{k: body}`.
fn named<'a>(v: &'a Value, k: &str) -> Option<&'a Value> {
    if kind(v) == Some(k) {
        Some(args(v))
    } else {
        v.get(k)
    }
}

/// Whether the event `e`, or one inside it, is an object leaving the battlefield.
fn leaves(e: &Value) -> bool {
    any(e, &mut |x| {
        named(x, "ZoneChange")
            .and_then(|z| z.get("from"))
            .is_some_and(|z| z.str() == Some("Battlefield"))
            || (x.get("event").and_then(Value::str) == Some("LeavesBattlefield"))
    })
}

/// Why the ability `a` cannot be compiled, if so.
pub fn refused(a: &Value) -> Option<Refusal> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    // A static or replacement ability works only while its source is there; one it grants waits.
    let still = matches!(kind(a), Some("Static" | "Conditional" | "Replacement"));
    let a = args(a);
    let mut refs: Vec<&str> = Vec::new();
    collect(a, &mut refs);
    if refs.is_empty() {
        return None;
    }
    if a.get("event").is_some_and(reads) {
        return Some(shape("trigger on a creature blocking an object"));
    }
    // What blocked the source as it left is in its last known information (CR 113.7a, 608.2h); of
    // another object nothing keeps it.
    if refs.iter().all(|k| *k == "Source") {
        return None;
    }
    // A trigger on an object leaving the battlefield: the source or the event's object.
    let gone = a.get("event").is_some_and(leaves);
    // A cost or an instruction that sacrifices, destroys or moves the object alone.
    let moved = any(a, &mut |x| {
        MOVES
            .iter()
            .filter_map(|k| named(x, k))
            .filter_map(|m| m.get("objects"))
            .filter(|o| kind(o) == Some("One"))
            .filter_map(|o| kind(args(o)).or(args(o).str()))
            .any(|k| refs.contains(&k))
    });
    let late = if still { any(a, &mut |x| named(x, "GrantAbility").is_some_and(|g| waits(g, false))) } else { waits(a, false) };
    (gone || moved || late).then(|| shape("creatures blocking an object that left"))
}

/// Whether the ability body `v` reads the creatures blocking its source or its event's object
/// where the answer matters after that object left. `own`: `v` is inside a bonus or counters.
fn waits(v: &Value, own: bool) -> bool {
    match kind(v) {
        Some("BlockingObject") => {
            let of = kind(args(v)).or(args(v).str());
            return matches!(of, Some("Source" | "EventSubject"));
        }
        Some("CountObjects") if own => return false,
        // Its condition is asked as the source is there; an ability it grants waits.
        Some("CreateContinuousEffect") if while_controlled(args(v)) => return false,
        _ => {}
    }
    match v {
        Value::Obj(m) => {
            let own = own || matches!(kind(v), Some("Pump" | "PutCounters"));
            m.iter().any(|(k, x)| k != "limits" && waits(x, own))
        }
        Value::Arr(a) => a.iter().any(|x| waits(x, own)),
        _ => false,
    }
}

/// Whether the effect `e` lasts only while a player controls its source (CR 611.2b).
fn while_controlled(e: &Value) -> bool {
    (e.get("duration").and_then(|d| d.get("WhileControlled")))
        .and_then(|w| w.get("object"))
        .is_some_and(|o| kind(o) == Some("Source"))
}

/// The kinds of the objects the filters inside `v` ask about.
fn collect<'a>(v: &'a Value, out: &mut Vec<&'a str>) {
    if kind(v) == Some("BlockingObject") {
        out.extend(kind(args(v)).or(args(v).str()));
    }
    match v {
        Value::Obj(m) => m.iter().for_each(|(_, x)| collect(x, out)),
        Value::Arr(a) => a.iter().for_each(|x| collect(x, out)),
        _ => {}
    }
}
