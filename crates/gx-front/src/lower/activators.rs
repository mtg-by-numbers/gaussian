//! `gx-front::lower::activators`: the `activators` member of an activated
//! ability's `limits` node (CR 602.2). Null is the controller alone; the
//! `All` kind is "any player may activate this ability", which sets
//! [`gx_ir::ability::Limits::any_player`]. Every other node refuses by name.
//! The `once` member ("activate only once", CR 602.5b) is read here too.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use crate::json::Value;
use crate::lower::{Refusal, kind, null, shape};

/// Whether `limits.activators` lets any player activate (CR 602.2): `false`
/// for null, `true` for `{"kind":"All"}` with no arguments, else the shared
/// `shape:activation limits` refusal.
pub(crate) fn any_player(l: &Value) -> Result<bool, Refusal> {
    let a = l.get("activators");
    if null(a) {
        return Ok(false);
    }
    match a {
        Some(n) if kind(n) == Some("All") && null(n.get("args")) => Ok(true),
        _ => Err(shape("activation limits")),
    }
}

/// Whether `limits.once` is set: "activate only once" (CR 602.5b), the
/// ability's whole life per object (CR 400.7). Anything but a boolean is the
/// shared `shape:activation limits` refusal.
pub(crate) fn once(l: &Value) -> Result<bool, Refusal> {
    match l.get("once") {
        Some(Value::Bool(b)) => Ok(*b),
        _ => Err(shape("activation limits")),
    }
}
