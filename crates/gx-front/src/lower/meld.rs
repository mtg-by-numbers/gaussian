//! `gx-front::lower::meld`: `Operation::Meld` and the `ObjectFilter::Name`
//! test it names its pair with (CR 701.42a, 701.42b).
//!
//! The pair is found by name; the melded card is named in the operation. The
//! operation's `entry` is the arrival the melded permanent would get beyond
//! the plain one: anything but the plain arrival refuses by name, since the
//! compiler has no way to give one yet.
//!
//! Design: [11-copy-faces.md](../../../../docs/hld/11-copy-faces.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use std::cell::RefCell;

use super::filter::set;
use super::{Refusal, empty, is_false, null, shape};
use crate::json::Value;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjRef};

thread_local! {
    /// The name of the face being lowered (CR 201.5): an `ObjectFilter::Name`
    /// equal to it lowers to a self-name test (`SharesNameWith(Source)`).
    static FACE_NAME: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Keeps the active face's name until dropped, restoring the previous one.
pub struct FaceNameGuard(Option<String>);

impl Drop for FaceNameGuard {
    fn drop(&mut self) {
        FACE_NAME.replace(self.0.take());
    }
}

/// Sets `name` as the active face name for [`named`] while the guard lives.
pub fn hold_name(name: &str) -> FaceNameGuard {
    let next = (!name.is_empty()).then(|| name.to_owned());
    FaceNameGuard(FACE_NAME.replace(next))
}

/// Clears the active face name while the guard lives (the payload of a granted ability, the
/// abilities of a token).
pub fn hold_no_name() -> FaceNameGuard {
    FaceNameGuard(FACE_NAME.replace(None))
}

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// `ObjectFilter::Name(s)`: the object's name is `s` (CR 201.2). When `s`
/// matches the active face's name (CR 201.5), lowers to
/// `Filter::SharesNameWith(ObjRef::Source)`; otherwise keeps `Filter::Named(s)`
/// (for meld partners or refusal by the compiler). An empty name refuses.
pub fn named(a: &Value) -> Result<Filter, Refusal> {
    match a.str() {
        Some(n) if !n.is_empty() => {
            if FACE_NAME.with_borrow(|f| f.as_deref() == Some(n)) {
                Ok(Filter::SharesNameWith(ObjRef::Source))
            } else {
                Ok(Filter::Named(n.to_owned()))
            }
        }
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
