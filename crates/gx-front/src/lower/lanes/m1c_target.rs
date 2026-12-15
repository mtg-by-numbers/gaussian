//! `gx-front::lower::lanes::m1c_target`: a trigger on a permanent becoming the
//! target of a spell or ability (CR 603.2, 115.1, 601.2c; #2368 M1P-15).
//!
//! The release's `EventSpec::BecomesTarget { kind: SpellOrAbility, objects,
//! by }` lowers to [`TriggerEvent::BecomesTarget`]. `by` is the targeting
//! spell or ability's controller: `AnySpellOrAbility` is every player, and
//! `ControlledByAPlayer` with one `Players` operand "you" or "an opponent".
//! Every other kind (a spell alone, an ability alone), `by` form or operand
//! refuses by name. In the body, `ControllerOf(EventStackObject)` is the
//! targeting spell or ability's controller, the event's player
//! ([`PlayerRef::EventSubject`](gx_ir::filter::PlayerRef::EventSubject);
//! `lower::evsubj`). The census kinds this event brings are accepted by
//! [`exempt`] only inside an ability whose event this lane lowers.

use super::Hooks;
use crate::json::Value;
use crate::lower::filter::{filter, player_set};
use crate::lower::lanes::Answer;
use crate::lower::{Refusal, args, kind};
use gx_ir::ability::TriggerEvent;
use gx_ir::filter::{PlayerRef, PlayerSet};

/// The parser kinds this lane lowers, accepted through [`exempt`] only.
pub const KINDS: &[&str] = &[];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    trigger_event: Some(trigger_event),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The kinds a lowered becomes-target ability carries.
const OWN: &[&str] = &[
    "EventSpec::BecomesTarget",
    "TargetingKind::SpellOrAbility",
    "ObjectRef::EventStackObject",
    "Operand::Players",
    "Operand::Term[SpellsAndAbilities/AnySpellOrAbility]",
    "Operand::Term[SpellsAndAbilities/ControlledByAPlayer]",
];

/// `{"BecomesTarget": {...}}`: this lane's event; `None` for every other spec.
fn trigger_event(v: &Value) -> Answer<TriggerEvent> {
    Some(becomes_target(v.get("BecomesTarget")?))
}

/// One `BecomesTarget` event spec.
fn becomes_target(b: &Value) -> Result<TriggerEvent, Refusal> {
    for (k, _) in b.obj().unwrap_or(&[]) {
        if !["kind", "objects", "by"].contains(&k.as_str()) {
            return Err(format!("shape:becomes target {k}"));
        }
    }
    if b.get("kind").and_then(Value::str) != Some("SpellOrAbility") {
        return Err("shape:becomes target kind".into());
    }
    let by = by(b.get("by").unwrap_or(&Value::Null))?;
    let objects = filter(b.get("objects").unwrap_or(&Value::Null))?;
    Ok(TriggerEvent::BecomesTarget { objects, by })
}

/// The `by` term: any controller, or one set of players that control it.
fn by(v: &Value) -> Result<PlayerSet, Refusal> {
    let t = args(v);
    if kind(v) != Some("Term") || t.get("family").and_then(Value::str) != Some("SpellsAndAbilities")
    {
        return Err("shape:becomes target by".into());
    }
    let ops = t.get("operands").and_then(Value::arr).unwrap_or(&[]);
    match (t.get("form").and_then(Value::str), ops) {
        (Some("AnySpellOrAbility"), []) => Ok(PlayerSet::All),
        (Some("ControlledByAPlayer"), [op]) if kind(op) == Some("Players") => {
            match player_set(args(op))? {
                s @ (PlayerSet::One(PlayerRef::You) | PlayerSet::Opponents(PlayerRef::You)) => {
                    Ok(s)
                }
                _ => Err("shape:becomes target players".into()),
            }
        }
        _ => Err("shape:becomes target by".into()),
    }
}

/// Whether `k` is lowered here inside `a` (unwrapping `WithPresentation`).
fn exempt(a: &Value, k: &str) -> bool {
    let mut cur = a;
    while kind(cur) == Some("WithPresentation") {
        cur = args(cur).get("ability").unwrap_or(&Value::Null);
    }
    OWN.contains(&k)
        && cur
            .get("args")
            .and_then(|t| t.get("event"))
            .and_then(|e| e.get("BecomesTarget"))
            .is_some_and(|b| becomes_target(b).is_ok())
}
