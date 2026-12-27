//! `gx-front::lower::lanes::m1_z8`: the M1Z-8 lane's lowering (CR 508.7):
//! `ChangeCombat { Reselect { objects: One(Target(i)) } }` lowers to
//! `Effect::ReselectAttack(Target(i))`; a reselect that is `optional` or
//! `players_only`, and every other combat change, refuses `shape:change combat`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::super::{args, kind, shape};
use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::effect::Effect;
use gx_ir::filter::ObjRef;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[
    "Operation::ChangeCombat",
    "CombatChange::Reselect",
];

/// This lane's hook: the reselect operation.
pub const HOOKS: Hooks = Hooks {
    effect: Some(change_combat),
    ..Hooks::NONE
};

/// One `Operation` by kind: `ChangeCombat` is this lane's; a reselect of one
/// target is `ReselectAttack`, every other change refuses.
fn change_combat(k: &str, a: &Value) -> Answer<Effect> {
    if k != "ChangeCombat" {
        return None;
    }
    let deny = || shape("change combat");
    let change = a.get("change").unwrap_or(&Value::Null);
    let Some(r) = change.get("Reselect") else {
        return Some(Err(deny()));
    };
    // A key this lane does not read would lower a broader change.
    if super::super::statics::check_keys(r, &["objects", "optional", "players_only"]).is_err()
        || r.get("optional") != Some(&Value::Bool(false))
        || r.get("players_only") != Some(&Value::Bool(false))
    {
        return Some(Err(deny()));
    }
    let objects = r.get("objects").unwrap_or(&Value::Null);
    if kind(objects) != Some("One") {
        return Some(Err(deny()));
    }
    Some(match crate::lower::filter::obj_ref(args(objects)) {
        Ok(o @ ObjRef::Target(_)) => Ok(Effect::ReselectAttack(o)),
        _ => Err(deny()),
    })
}
