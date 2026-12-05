//! `gx-front::lower::lanes::m1_z8`: the M1Z-8 lane's lowering (CR 508.7,
//! 603.4, 500.1). Two shapes:
//!
//! - A trigger event `Filtered { condition: Window(DeclareAttackers), event }`
//!   ("when this enters during the declare attackers step"): the inner event
//!   lowers as any other, and the window leads the body as
//!   `Effect::Intervening(Cond::OnEvent(Cond::DuringStep(DeclareAttackers)))`,
//!   a fact of the event tested when it occurs and never at resolution (CR
//!   603.4). There is no condition hook, so the lane works at the `triggered`
//!   hook. Any other `TurnWindow` keeps today's refusal.
//! - `ChangeCombat { Reselect { objects: One(Target(i)) } }` lowers to
//!   `Effect::ReselectAttack(Target(i))` (CR 508.7); a reselect that is
//!   `optional` or `players_only`, and every other combat change, refuses
//!   `shape:change combat`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::super::{args, kind, shape};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::triggered as shared_triggered;
use gx_ir::ability::{Ability, Step};
use gx_ir::effect::Effect;
use gx_ir::filter::ObjRef;
use gx_ir::flow::Cond;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[
    "Operation::ChangeCombat",
    "CombatChange::Reselect",
    "Condition::Window",
    "TurnWindow::DeclareAttackers",
];

/// This lane's hooks: a trigger with the declare attackers window, and the
/// reselect operation.
pub const HOOKS: Hooks = Hooks {
    triggered: Some(triggered),
    effect: Some(change_combat),
    ..Hooks::NONE
};

/// A triggered ability whose event is `Filtered` by the declare attackers
/// window (CR 603.4): the shared lowering of the ability on the inner event,
/// then the window as the leading intervening condition.
fn triggered(x: &Value, ev: &Value) -> Answer<Ability> {
    let f = ev.get("Filtered")?;
    let c = f.get("condition")?;
    if kind(c) != Some("Window") || args(c).str() != Some("DeclareAttackers") {
        return None;
    }
    let inner = f.get("event")?;
    Some(shared_triggered(x, inner).map(|a| match a {
        Ability::Triggered { event, mut body } => {
            body.effects.insert(
                0,
                Effect::Intervening(Cond::OnEvent(Box::new(Cond::DuringStep(
                    Step::DeclareAttackers,
                )))),
            );
            Ability::Triggered { event, body }
        }
        other => other,
    }))
}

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
