//! The destination replacement with a rider, `Repl::DiesExileInstead` (CR
//! 614.1a, 614.6, 111.1): the event is `ZoneChange` battlefield to graveyard of
//! a creature an opponent controls (a token too, or only a nontoken); the body
//! is the move to exile and one creation of a token under you, either as
//! `ModifyEvent` `SetDestination` then `CreateTokens`, or as a `Move` of the
//! event's subject to exile then a `ReflexiveTrigger` of one creation ("When
//! you do"; a reflexive triggered ability the replacement pends, CR 603.12,
//! 603.7a, 603.7f: `reflexive`). The first form makes the token in the same
//! modified event.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{args, filter, kind};
use crate::json::Value;
use gx_ir::ability::Repl;
use gx_ir::effect::Effect;
use gx_ir::filter::{CardType, Filter, PlayerRef, Relation};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// An opponent's nontoken creature that would die is exiled and a token is
/// created instead (CR 614.1a, 614.6, 111.1): the battlefield-to-graveyard
/// move of exactly that set, replaced by the move to exile and one creation
/// of a token under you.
pub(super) fn dies_exile_instead(zone: &Value, x: &Value) -> Option<Repl> {
    if field(zone, "from").str() != Some("Battlefield")
        || field(zone, "to").str() != Some("Graveyard")
    {
        return None;
    }
    let objects = filter::filter(field(zone, "objects")).ok()?;
    let creature = [
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::Opponent),
    ];
    let nontoken = Filter::AllOf(
        [
            creature.to_vec(),
            vec![Filter::Not(Box::new(Filter::Token))],
        ]
        .concat(),
    );
    // A token that dies is exiled too when the filter does not say nontoken.
    if objects != nontoken && objects != Filter::AllOf(creature.to_vec()) {
        return None;
    }
    let ins = x.get("body")?.get("instructions")?.arr()?;
    let [dest, make] = ins else {
        return None;
    };
    let op = args(make).get("operation")?;
    let reflexive =
        super::replace::change(dest).and_then(|c| c.get("SetDestination")?.str()) != Some("Exile");
    let made = if !reflexive {
        if kind(make) != Some("Effect") || kind(op) != Some("CreateTokens") {
            return None;
        }
        super::tokens::effects(args(op)).ok()?
    } else {
        reflexive_made(dest, make, op)?
    };
    let [Effect::CreateTokens(token)] = made.as_slice() else {
        return None;
    };
    let token = token.clone();
    if token.who != PlayerRef::You {
        return None;
    }
    Some(if reflexive {
        Repl::DiesExileInsteadReflexive { objects, token }
    } else {
        Repl::DiesExileInstead { objects, token }
    })
}

/// What the reflexive form makes: the move of the event's subject to plain
/// exile, then a reflexive trigger of one creation on that move.
fn reflexive_made(dest: &Value, make: &Value, op: &Value) -> Option<Vec<Effect>> {
    // "Exile it instead. When you do, create a token": the move of the
    // event's subject to exile, then a reflexive trigger of one creation.
    let mv = args(dest).get("operation")?;
    let mv_args = args(mv);
    if kind(dest) != Some("Effect")
        || kind(mv) != Some("Move")
        || kind(field(mv_args, "objects")) != Some("One")
        || kind(args(field(mv_args, "objects"))) != Some("EventSubject")
        || !plain_exile(field(mv_args, "destination"))
        || !field(mv_args, "qualifiers").arr()?.is_empty()
        || kind(make) != Some("Effect")
        || kind(op) != Some("ReflexiveTrigger")
        || !field(args(op), "condition").is_null()
    {
        return None;
    }
    // CR 603.12: "when you do" is the move just made, and the trigger
    // targets nothing (its row has no target slot).
    let ann = field(args(op), "announcement");
    let untargeted =
        field(ann, "modes").is_null() && field(ann, "targets").arr().is_some_and(<[_]>::is_empty);
    if field(args(op), "performed").int() != field(args(dest), "result").int()
        || field(args(dest), "result").is_null()
        || !untargeted
    {
        return None;
    }
    let [inner] = args(op).get("body")?.get("instructions")?.arr()? else {
        return None;
    };
    if kind(inner) != Some("Effect") {
        return None;
    }
    let made = args(inner).get("operation")?;
    (kind(made) == Some("CreateTokens")).then(|| super::tokens::effects(args(made)).ok())?
}

/// A face-up exile with nothing it arrives with (no counters, no states).
fn plain_exile(dest: &Value) -> bool {
    let Some(x) = dest.get("Exile") else {
        return false;
    };
    let arrival = field(x, "arrival");
    field(arrival, "counters")
        .arr()
        .is_some_and(<[_]>::is_empty)
        && field(arrival, "states").arr().is_some_and(<[_]>::is_empty)
        && field(x, "visibility").str() == Some("FaceUp")
}
