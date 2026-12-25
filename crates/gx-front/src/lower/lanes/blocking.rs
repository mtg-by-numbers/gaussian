//! `gx-front::lower::lanes::blocking`: the abilities about the creatures blocking an object
//! (CR 509.1g) that the engine cannot answer yet.
//!
//! The filter reads the pairs of the combat table. An attacker that has left the battlefield is
//! out of all of them (CR 506.4), and what blocked it as it last existed (CR 608.2h) is not
//! kept, so an ability that always acts after it left is refused by name; so is a trigger whose
//! event is about such a creature, for the event is matched after the pairs are gone.
//! [`super::super::ability`] asks [`refused`] of every ability.

use super::super::{args, kind, shape};
use super::Hooks;
use crate::lower::Refusal;
use crate::json::Value;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[];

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
    let a = args(a);
    let mut refs: Vec<&str> = Vec::new();
    collect(a, &mut refs);
    if refs.is_empty() {
        return None;
    }
    if a.get("event").is_some_and(reads) {
        return Some(shape("trigger on a creature blocking an object"));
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
    (gone || moved).then(|| shape("creatures blocking an object that left"))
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
