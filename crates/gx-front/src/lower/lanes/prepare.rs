//! `gx-front::lower::lanes::prepare`: "becomes prepared" (CR 723.3a).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `Keyword` of `KeywordAction::Prepare { object }`, the actor the ability's controller, `object` the source or a target | `Effect::Prepare(One(object))` | 723.3a |
//!
//! Any other object (a set, a filter) or actor refuses by its shape
//! (`shape:prepare ...`); nothing is dropped.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::lower::filter::obj_ref;
use crate::lower::{args, kind, shape};
use crate::json::Value;
use gx_ir::effect::Effect;
use gx_ir::filter::ObjSet;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["KeywordAction::Prepare"];

/// This lane's hooks: the keyword action.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    ..Hooks::NONE
};

/// CR 723.3a: one object becomes prepared.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    let p = a.get("action")?.get("Prepare")?;
    if k != "Keyword" {
        return None;
    }
    let actor = a.get("actor").unwrap_or(&Value::Null);
    if kind(actor) != Some("One") || kind(args(actor)) != Some("AbilityController") {
        return Some(Err(shape("prepare actor")));
    }
    let ok_keys = p
        .obj()
        .is_some_and(|m| m.len() == 1 && m.iter().all(|(n, _)| n == "object"));
    let Some(obj) = p.get("object").filter(|_| ok_keys) else {
        return Some(Err(shape("prepare")));
    };
    Some(obj_ref(obj).map(|o| Effect::Prepare(ObjSet::One(o))))
}
