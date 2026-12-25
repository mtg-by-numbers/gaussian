//! `gx-front::lower::lanes::leave_combat`: "remove [an object] from combat" (CR 506.4).
//!
//! `Keyword { action: RemoveFromCombat { object }, actor: One(AbilityController) }` lowers to
//! [`Effect::RemoveFromCombat`] of the object as `filter::obj_ref` reads it: the source, a
//! target, the event's object or the permanent the source is attached to. An object that
//! reading refuses keeps its refusal, and another actor refuses `shape:remove from combat actor`.
//!
//! One card's data (g0.25.5) puts its next sentence, a move of the revealed card to the bottom
//! of the library, inside the branch that removes the creature; the text moves the card either
//! way. A branch that removes and then moves a card to a library refuses
//! (`shape:library move in a removal branch`).
//!
//! Design: [10-combat.md](../../../../../docs/hld/10-combat.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::obj_ref;
use crate::lower::{args, kind, shape};
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::ObjRef;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["KeywordAction::RemoveFromCombat"];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    ..Hooks::NONE
};

/// The name of an instruction's `Keyword` action or operation.
fn op(i: &Value) -> Option<(&str, &Value)> {
    let o = args(i).get("operation")?;
    Some((kind(o)?, args(o)))
}

/// Whether some branch in `v` removes an object from combat and then moves a card to a library.
fn misread_branch(v: &Value) -> bool {
    let here = v.get("then").and_then(|b| b.get("instructions")).and_then(Value::arr);
    let hit = here.is_some_and(|xs| {
        let removes = |i: &Value| {
            op(i).is_some_and(|(k, a)| {
                k == "Keyword" && a.get("action").and_then(|x| x.get("RemoveFromCombat")).is_some()
            })
        };
        let moves = |i: &Value| {
            op(i).is_some_and(|(k, a)| {
                k == "Move" && a.get("destination").and_then(|d| d.get("Library")).is_some()
            })
        };
        xs.iter().position(removes).is_some_and(|at| xs.iter().skip(at + 1).any(moves))
    });
    hit || match v {
        Value::Obj(kv) => kv.iter().any(|(_, x)| misread_branch(x)),
        Value::Arr(xs) => xs.iter().any(misread_branch),
        _ => false,
    }
}

/// The refusal of an ability with a [`misread_branch`]; `None` for every other ability.
fn ability(a: &Value) -> Answer<Ability> {
    misread_branch(a).then(|| Err(shape("library move in a removal branch")))
}

/// "Remove it from combat" (CR 506.4); `None` for every other operation.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    let x = a.get("action")?.get("RemoveFromCombat")?;
    if k != "Keyword" {
        return None;
    }
    let actor = a.get("actor").unwrap_or(&Value::Null);
    if kind(actor) != Some("One") || kind(args(actor)) != Some("AbilityController") {
        return Some(Err(shape("remove from combat actor")));
    }
    let object = obj_ref(x.get("object").unwrap_or(&Value::Null));
    // Wrong lowering (CR 506.4): the source of the ability leaves combat instead.
    if crate::toggle::on("remove-from-combat-takes-the-source") {
        return Some(object.map(|_| Effect::RemoveFromCombat(ObjRef::Source)));
    }
    Some(object.map(Effect::RemoveFromCombat))
}
