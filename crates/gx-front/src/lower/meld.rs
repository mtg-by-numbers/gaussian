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

/// `ObjectFilter::Name(s)`: the object's name is `s` (CR 201.2). An empty
/// name is no name and refuses.
pub fn named(a: &Value) -> Result<Filter, Refusal> {
    match a.str() {
        Some(n) if !n.is_empty() => Ok(Filter::Named(n.to_owned())),
        _ => Err(shape("name")),
    }
}

/// `Operation::Meld { objects, into, entry }` (CR 701.42a): the plain arrival
/// only; a controller, a tapped entry, counters or states refuse.
pub fn meld(a: &Value) -> Result<Effect, Refusal> {
    let e = field(a, "entry");
    let plain = null(e.get("controller"))
        && e.get("tapped").is_none_or(|t| is_false(Some(t)))
        && empty(e.get("counters"))
        && empty(e.get("states"));
    if !plain {
        return Err(shape("meld entry"));
    }
    let into = match field(a, "into").str() {
        Some(n) if !n.is_empty() => n.to_owned(),
        _ => return Err(shape("meld name")),
    };
    Ok(Effect::Meld {
        objects: set(field(a, "objects"))?,
        into,
    })
}
