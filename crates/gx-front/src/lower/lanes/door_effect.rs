//! `gx-front::lower::lanes::door_effect`: effects that unlock or lock a door of
//! a Room (CR 709.5f, 709.5g).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `Keyword` of `KeywordAction::UnlockDoor { object }`, the actor the ability's controller | `Effect::UnlockDoor(One(object))` | 709.5f |
//! | `Keyword` of `KeywordAction::LockOrUnlockDoor { object }`, the same actor | `Effect::LockOrUnlockDoor(One(object))` | 709.5g |
//!
//! `object` is the source or a target; any other actor or object refuses by its
//! shape (`shape:door effect ...`), nothing is dropped.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::obj_ref;
use crate::lower::{args, kind, shape};
use gx_ir::effect::Effect;
use gx_ir::filter::ObjSet;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["KeywordAction::UnlockDoor", "KeywordAction::LockOrUnlockDoor"];

/// This lane's hooks: the keyword action.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    ..Hooks::NONE
};

/// CR 709.5f, 709.5g: one Room has a door unlocked, or locked or unlocked.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k != "Keyword" {
        return None;
    }
    let act = a.get("action")?;
    let (flip, p) = match (act.get("UnlockDoor"), act.get("LockOrUnlockDoor")) {
        (Some(p), None) => (false, p),
        (None, Some(p)) => (true, p),
        _ => return None,
    };
    let actor = a.get("actor").unwrap_or(&Value::Null);
    if kind(actor) != Some("One") || kind(args(actor)) != Some("AbilityController") {
        return Some(Err(shape("door effect actor")));
    }
    let ok_keys = p
        .obj()
        .is_some_and(|m| m.len() == 1 && m.iter().all(|(n, _)| n == "object"));
    let Some(obj) = p.get("object").filter(|_| ok_keys) else {
        return Some(Err(shape("door effect")));
    };
    Some(obj_ref(obj).map(|o| {
        let set = ObjSet::One(o);
        if flip {
            Effect::LockOrUnlockDoor(set)
        } else {
            Effect::UnlockDoor(set)
        }
    }))
}
