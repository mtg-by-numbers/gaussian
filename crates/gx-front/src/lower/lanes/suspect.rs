//! `gx-front::lower::lanes::suspect`: suspect and its end on real cards (CR 701.60a to 701.60d).
//!
//! `KeywordEach { action: "Suspect", actor: One(AbilityController), objects }` lowers to one
//! [`KeywordAct::Suspect`] per arm of `objects`, "Unsuspect" to one [`KeywordAct::Unsuspect`].
//! Any other actor refuses `shape:suspect actor`, any other key `shape:suspect`. "Is suspected" as a
//! filter or a condition keeps its kind refusal (`ObjectState::Suspected`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::super::filter::set_list;
use super::super::{Refusal, args, kind, shape};
use super::Hooks;
use crate::json::Value;
use gx_ir::effect::{Effect, KeywordAct};

/// The parser kinds this lane lowers.
pub const KINDS: &[&str] = &[
    "ObjectKeywordAction::Suspect",
    "ObjectKeywordAction::Unsuspect",
];

/// This lane's hooks: none, [`each`] is asked by name.
pub const HOOKS: Hooks = Hooks::NONE;

/// The effects of a suspect or its end, or `None` when `a` is another action.
pub(crate) fn each(a: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    let on = match a.get("action").and_then(Value::str) {
        Some("Suspect") => true,
        Some("Unsuspect") => false,
        _ => return None,
    };
    Some(lower(a, on))
}

fn lower(a: &Value, on: bool) -> Result<Vec<Effect>, Refusal> {
    let at = |k: &str| a.get(k).unwrap_or(&Value::Null);
    if super::super::statics::check_keys(a, &["action", "actor", "objects"]).is_err() {
        return Err(shape("suspect"));
    }
    let who = at("actor");
    if kind(who) != Some("One") || kind(args(who)) != Some("AbilityController") {
        return Err(shape("suspect actor"));
    }
    let mut sets = Vec::new();
    set_list(at("objects"), &mut sets)?;
    let act = |s| {
        Effect::KeywordAct(Box::new(if on {
            KeywordAct::Suspect(s)
        } else {
            KeywordAct::Unsuspect(s)
        }))
    };
    Ok(sets.into_iter().map(act).collect())
}
