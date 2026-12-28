//! `gx-front::lower::meld`: `Operation::Meld` and the `ObjectFilter::Name`
//! test it names its pair with (CR 701.42a, 701.42b).
//!
//! The pair is found by name; the melded card is named in the operation. The
//! operation's `entry` is the arrival the melded permanent would get beyond
//! the plain one: anything but the plain arrival refuses by name, since the
//! compiler has no way to give one yet.
//!
//! Design: [11-copy-faces.md](../../../../docs/hld/11-copy-faces.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::set;
use super::{Refusal, empty, is_false, null, shape};
use crate::json::Value;
use gx_ir::effect::Effect;
use gx_ir::filter::Filter;

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// `ObjectFilter::Name(s)`: the object's name is `s` (CR 201.2), also when `s` is the name of the
/// card the text is printed on: "named" and a name is a card name, and stays that one when the
/// object has another name now. Text by which an object means itself (CR 201.5) is no `Name` in
/// the release but an `ObjectReference::Source`. An empty name refuses.
pub fn named(a: &Value) -> Result<Filter, Refusal> {
    match a.str() {
        Some(n) if !n.is_empty() => Ok(Filter::Named(n.to_owned())),
        _ => Err(shape("name")),
    }
}

/// The name of the card an `Operation::Meld`'s pair makes, for the plain
/// arrival only (CR 701.42a); a controller, a tapped entry, counters or states
/// refuse, and so does no name.
pub fn into_name(a: &Value) -> Result<String, Refusal> {
    let e = field(a, "entry");
    let plain = null(e.get("controller"))
        && e.get("tapped").is_none_or(|t| is_false(Some(t)))
        && empty(e.get("counters"))
        && empty(e.get("states"));
    if !plain {
        return Err(shape("meld entry"));
    }
    match field(a, "into").str() {
        Some(n) if !n.is_empty() => Ok(n.to_owned()),
        _ => Err(shape("meld name")),
    }
}

/// `Operation::Meld { objects, into, entry }` (CR 701.42a) on a set of its own.
pub fn meld(a: &Value) -> Result<Effect, Refusal> {
    let into = into_name(a)?;
    Ok(Effect::Meld {
        objects: set(field(a, "objects"))?,
        into,
    })
}

/// Whether `v` holds an `Operation::Meld`, the instruction that melds a pair (CR 701.42a).
pub fn instructs(v: &Value) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(instructs),
        Value::Obj(kv) => {
            v.get("kind").and_then(Value::str) == Some("Meld")
                || kv.iter().any(|(_, x)| instructs(x))
        }
        _ => false,
    }
}

/// Whether `v` holds an `ObjectFilter::Name` of a name other than `partner`'s
/// (any, when there is no partner).
pub fn foreign_name(v: &Value, partner: Option<&str>) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(|x| foreign_name(x, partner)),
        Value::Obj(kv) => {
            (v.get("kind").and_then(Value::str) == Some("Name")
                && v.get("args").and_then(Value::str) != partner)
                || kv.iter().any(|(_, x)| foreign_name(x, partner))
        }
        _ => false,
    }
}
