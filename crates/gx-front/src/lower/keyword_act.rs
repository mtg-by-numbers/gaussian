//! `gx-front::lower::keyword_act`: `KeywordAction`s that lower to
//! [`Effect::KeywordAct`] (CR 701). Design: `docs/hld/02-ir-program-filters.md`.

use super::filter::{number, obj_ref};
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::effect::{Effect, KeywordAct};

/// The member `k` of an object, or null.
fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Lowers `KeywordAction::Connive` (CR 701.50a): the one permanent named
/// connives, and the actor is that object's controller. A count is a number
/// ("connives 2", CR 701.50e); an actor other than the object's controller
/// refuses by its shape.
pub(super) fn connive(a: &Value, x: &Value) -> Result<Effect, Refusal> {
    if super::statics::check_keys(x, &["amount", "object"]).is_err() {
        return Err(shape("connive"));
    }
    let actor = field(a, "actor");
    let by_controller = kind(actor) == Some("One")
        && kind(args(actor)) == Some("ControllerOf")
        && args(args(actor)) == field(x, "object");
    if !by_controller {
        return Err(shape("connive actor"));
    }
    let n = match x.get("amount") {
        None | Some(Value::Null) => gx_ir::value::Value::Fixed(1),
        Some(v) => number(v)?,
    };
    Ok(Effect::KeywordAct(Box::new(KeywordAct::Connive(
        obj_ref(field(x, "object"))?,
        n,
    ))))
}
