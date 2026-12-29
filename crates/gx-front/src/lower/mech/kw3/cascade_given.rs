//! Cascade or ripple given to the spells a player casts (CR 702.85a, 702.85c, 702.60a, 603.2): a
//! static whose one change is `PlayerRule::SpellsHaveAbilities` of a list of
//! cascade or ripple terms, for the permanent's controller, lowers to one triggered
//! ability per term: when you cast a spell that passes the filter (from the
//! named zone, tested as it is cast), the cascade body of
//! [`super::cascade::body`] (or [`super::cascade::ripple_body`]) with the event's spell in place of the source. Two
//! terms are two abilities, each with its own cards (CR 702.85c). Given to the nth spell of a turn alone, it is
//! the row's count, which hears the casts before the permanent came too (CR 603.2). Any other
//! ability given to spells, or another shape returns `None` and keeps today's refusal.
//!
//! The row is a [`TriggerEvent::CastGiven`]: the ability is the spell's own,
//! so the spell is its source (CR 113.7). Wrong lowering (scenario mutant): one
//! ability for a list of two.

use super::cascade;
use crate::json::Value;
use crate::lower::{Refusal, args, kind, null, shape};
use crate::toggle;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;

/// The abilities a printed static giving cascade or ripple to spells lowers to, or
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
    if kind(change) != Some("PlayerRule") {
        return None;
    }
    let list = rule.get("abilities")?;
    let terms = args(list).arr().filter(|_| kind(list) == Some("List"))?;
    let bodies: Option<Vec<Body>> = terms.iter().map(given).collect();
    Some(lower(rule, bodies.filter(|b| !b.is_empty())?))
}

/// The body of a cascade term, or of a ripple term with a fixed number (CR 702.85a, 702.60a).
fn given(t: &Value) -> Option<Body> {
    let of = ObjRef::EventSubject;
    let x = args(t);
    if kind(t) != Some("Term")
        || kind(x).is_some()
        || x.get("family").and_then(Value::str) != Some("SpellEffect")
    {
        return None;
    }
    match (x.get("form")?.str()?, x.get("operands")?.arr()?) {
        ("Cascade", []) => Some(cascade::body(of)),
        ("Ripple", [n]) if kind(n) == Some("Number") && kind(args(n)) == Some("Constant") => {
            let n = i32::try_from(args(args(n)).int()?).ok()?;
            Some(cascade::ripple_body(n, of))
        }
        _ => None,
    }
}

/// One cast trigger per instance of the given abilities.
fn lower(rule: &Value, mut bodies: Vec<Body>) -> Result<Vec<Ability>, Refusal> {
    let from = match rule.get("from") {
        None | Some(Value::Null) => None,
        Some(z) => match z.str() {
            Some("Hand") => Some(Zone::Hand),
            Some("Graveyard") => Some(Zone::Graveyard),
            Some("Exile") => Some(Zone::Exile),
            _ => return Err(shape("cast from zone")),
        },
    };
    let nth = match rule.get("nth_each_turn") {
        n if null(n) => None,
        n => Some(
            n.filter(|n| kind(n) == Some("Constant"))
                .and_then(|n| u8::try_from(args(n).int()?).ok())
                .filter(|n| *n > 0)
                .ok_or_else(|| shape("nth spell with an ability"))?,
        ),
    };
    if nth.is_some() && from.is_some() {
        return Err(shape("nth spell from a zone"));
    }
    // Wrong lowering (scenario mutant): each such spell of the turn has it.
    let nth = nth.filter(|_| !toggle::on("cascade-given-to-every-spell"));
    let mut spells = crate::lower::filter::filter(rule.get("spells").unwrap_or(&Value::Null))?;
    // The zone is a condition of each trigger (CR 603.4). The count of the turn's casts asks it too.
    let from = match (&spells, from) {
        (Filter::CastFrom(z), None) => Some(*z),
        (_, from) => from,
    };
    if nth.is_none() && matches!(spells, Filter::CastFrom(_)) {
        spells = Filter::Any;
    }
    if toggle::on("cascade-given-once") {
        bodies.truncate(1);
    }
    // Wrong lowering (scenario mutant): every player's casts.
    let caster = if toggle::on("cast-grant-any-caster") {
        PlayerSet::All
    } else {
        PlayerSet::One(PlayerRef::You)
    };
    Ok(bodies
        .into_iter()
        .map(|mut body| {
            if let Some(z) = from {
                let at = Effect::Intervening(Cond::OnEvent(Box::new(Cond::SpellCastFrom(z))));
                body.effects.insert(0, at);
            }
            let given = TriggerEvent::CastGiven {
                players: caster,
                spells: spells.clone(),
            };
            let event = match nth {
                Some(n) => TriggerEvent::NthEachTurn(Box::new(given), n),
                None => given,
            };
            Ability::Triggered { event, body }
        })
        .collect())
}
