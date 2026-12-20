//! Cascade given to the spells a player casts (CR 702.85a, 702.85c, 603.2): a
//! static whose one change is `PlayerRule::SpellsHaveAbilities` of a list of
//! cascade terms, for the permanent's controller, lowers to one triggered
//! ability per term: when you cast a spell that passes the filter (from the
//! named zone, tested as it is cast), the cascade body of
//! [`super::cascade::body`] with the event's spell in place of the source. Two
//! terms are two abilities, each with its own cards (CR 702.85c). Any other
//! ability given to spells, a count of casts each turn, or another shape
//! returns `None` and keeps today's refusal.
//!
//! The row is a [`TriggerEvent::CastGiven`]: the ability is the spell's own,
//! so the spell is its source (CR 113.7). Wrong lowering (scenario mutant): one
//! ability for a list of two.

use super::cascade;
use crate::json::Value;
use crate::lower::{Refusal, args, kind, null, shape};
use crate::toggle;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjRef, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;

/// The abilities a printed static giving cascade to spells lowers to, or
/// `None` when `a` is not one.
pub fn abilities(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    if kind(a) != Some("Static") {
        return None;
    }
    let x = args(a);
    if x.get("kind").and_then(Value::str) != Some("Ordinary") {
        return None;
    }
    let me = x.get("affected")?.get("Players")?;
    if kind(me) != Some("One") || kind(args(me)) != Some("AbilityController") {
        return None;
    }
    let [change] = x.get("changes")?.arr()? else {
        return None;
    };
    let rule = args(change).get("SpellsHaveAbilities")?;
    if kind(change) != Some("PlayerRule") || !null(rule.get("nth_each_turn")) {
        return None;
    }
    let list = rule.get("abilities")?;
    let terms = args(list).arr().filter(|_| kind(list) == Some("List"))?;
    let cascade_term = |t: &Value| {
        let t = args(t);
        kind(t).is_none()
            && t.get("family").and_then(Value::str) == Some("SpellEffect")
            && t.get("form").and_then(Value::str) == Some("Cascade")
            && t.get("operands")
                .and_then(Value::arr)
                .is_some_and(<[Value]>::is_empty)
    };
    if terms.is_empty()
        || !terms
            .iter()
            .all(|t| kind(t) == Some("Term") && cascade_term(t))
    {
        return None;
    }
    Some(lower(rule, terms.len()))
}

/// Whether the operand and rule kinds of a static giving cascade are lowered
/// by [`abilities`]: only when the whole static lowers (the census reads each
/// kind of a face, and these name no other shape).
pub fn exempt(a: &Value, k: &str) -> bool {
    matches!(
        k,
        "Operand::List" | "Operand::Term[SpellEffect/Cascade]" | "PlayerRule::SpellsHaveAbilities"
    ) && matches!(abilities(a), Some(Ok(_)))
}

/// One cascade trigger per instance of the given ability.
fn lower(rule: &Value, n: usize) -> Result<Vec<Ability>, Refusal> {
    let from = match rule.get("from") {
        None | Some(Value::Null) => None,
        Some(z) => match z.str() {
            Some("Hand") => Some(Zone::Hand),
            Some("Graveyard") => Some(Zone::Graveyard),
            Some("Exile") => Some(Zone::Exile),
            _ => return Err(shape("cast from zone")),
        },
    };
    let spells = crate::lower::filter::filter(rule.get("spells").unwrap_or(&Value::Null))?;
    let of = ObjRef::EventSubject;
    let n = if toggle::on("cascade-given-once") {
        1
    } else {
        n
    };
    Ok((0..n)
        .map(|_| {
            let mut body = cascade::body(of);
            if let Some(z) = from {
                let at = Effect::Intervening(Cond::OnEvent(Box::new(Cond::SpellCastFrom(z))));
                body.effects.insert(0, at);
            }
            Ability::Triggered {
                event: TriggerEvent::CastGiven {
                    players: PlayerSet::One(PlayerRef::You),
                    spells: spells.clone(),
                },
                body,
            }
        })
        .collect())
}
