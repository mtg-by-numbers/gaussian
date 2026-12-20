//! `gx-front::lower::lanes::dungeon`: a dungeon card's rooms (CR 309.2, 309.4).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `DungeonRoom { name, leads_to, body }`, `body` a spell ability | `Ability::Triggered` of `TriggerEvent::Room { name, leads_to }` with that body | 309.4 |
//!
//! | `PlayerState` `CompletedDungeon` of the ability's controller | `Cond::Compare(DungeonsCompleted(You), Ge, 1)` | 309.7 |
//!
//! | `Unique` of `VentureOnlyByName` | `Ability::Keyword(Keyword::VentureOnlyByName)` | 701.49d |
//!
//! A room is lowered in the order the face lists it, which `gx-compile` reads as
//! top down. Any other key, or a body that is not one spell ability, refuses by
//! its shape. "Venture into the dungeon" is `lower::tokens::keyword_actions`'.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md), "Dungeons".

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{args, kind, shape};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::filter::PlayerRef;
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};
use gx_ir::keyword::Keyword;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["Ability::DungeonRoom"];

/// This lane's hooks: the room ability.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// One `DungeonRoom` ability.
fn ability(a: &Value) -> Answer<Ability> {
    if by_name_only(a) {
        return Some(Ok(Ability::Keyword(Keyword::VentureOnlyByName)));
    }
    (kind(a) == Some("DungeonRoom")).then(|| room(args(a)))
}

/// The release's flag of a dungeon only a named venture begins (CR 701.49d).
fn by_name_only(a: &Value) -> bool {
    kind(a) == Some("Unique") && args(a).str() == Some("VentureOnlyByName")
}

/// The flag's own kinds lower here, and no other unique ability's.
fn exempt(a: &Value, k: &str) -> bool {
    by_name_only(a) && matches!(k, "Ability::Unique" | "UniqueAbility::VentureOnlyByName")
}

fn room(x: &Value) -> Result<Ability, crate::lower::Refusal> {
    let keys = x.obj().is_some_and(|m| {
        m.len() == 3
            && m.iter()
                .all(|(k, _)| matches!(k.as_str(), "name" | "leads_to" | "body"))
    });
    let name = x.get("name").and_then(Value::str);
    let leads = x.get("leads_to").and_then(Value::arr);
    let (true, Some(name), Some(leads), Some(body)) = (keys, name, leads, x.get("body")) else {
        return Err(shape("dungeon room"));
    };
    let leads_to = leads
        .iter()
        .map(|v| v.str().map(str::to_owned).ok_or_else(|| shape("room arrow")))
        .collect::<Result<Vec<_>, _>>()?;
    let Ability::Spell(body) = crate::lower::ability::ability(body)? else {
        return Err(shape("dungeon room body"));
    };
    Ok(Ability::Triggered {
        event: TriggerEvent::Room {
            name: name.to_owned(),
            leads_to,
        },
        body,
    })
}

/// `a` names the controller and a completed dungeon (CR 309.7).
pub(super) fn is_completed_you(a: &Value) -> bool {
    a.get("state").and_then(Value::str) == Some("CompletedDungeon")
        && a.get("player").is_some_and(|p| kind(p) == Some("AbilityController"))
}

/// The controller has completed a dungeon: the completed count is at least one (CR 309.7).
pub(super) fn completed_cond() -> Cond {
    Cond::Compare(
        Num::Expr(Box::new(Expr::DungeonsCompleted(PlayerRef::You))),
        Cmp::Ge,
        Num::Fixed(1),
    )
}

/// Whether `v` holds a `PlayerState` of `CompletedDungeon` for the controller.
fn has_completed_test(v: &Value) -> bool {
    match v {
        Value::Arr(a) => a.iter().any(has_completed_test),
        Value::Obj(m) => {
            (kind(v) == Some("PlayerState") && is_completed_you(args(v)))
                || m.iter().any(|(_, x)| has_completed_test(x))
        }
        _ => false,
    }
}

/// Exempts the parser kinds of the completed-dungeon test inside an ability that
/// holds it for the controller.
pub(super) fn exempt_completed(a: &Value, k: &str) -> bool {
    matches!(k, "Condition::PlayerState" | "PlayerState::CompletedDungeon") && has_completed_test(a)
}
