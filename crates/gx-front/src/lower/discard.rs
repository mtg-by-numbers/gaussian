//! `gx-front::lower::discard`: the discard lowering family: a player discarding cards from their hand (CR 701.9).
//!
//! | Operation | Lowers to |
//! |---|---|
//! | `Discard { amount, players, random }` | `Discard::Cards` (the amount is a number the lowering already reads: a constant, X, a count) |
//! | `EventSpec::Discard { grouping: Card, kind: Any or Cycling, players, cards, source_only }` | `TriggerEvent::Discarded` ([`event`]) |
//! | `EventSpec::Discard { grouping: Player, players: One(You), .. }` | `TriggerEvent::Batch(Box::new(TriggerEvent::Discarded { .. }))` (CR 603.2c) |
//!
//! "Discard your hand" is the grammar's count of the cards in that hand, so it
//! lowers as a count that reaches every card and the engine poses no choice.
//!
//! Refused by name: any `players` or `amount` the
//! shared lowering refuses. The cost form ("discard a card" paid) is
//! `CostPart::Discard`, not an operation, and keeps its path.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{filter, number, player_set};
use super::{Refusal, shape};
use crate::json::Value;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::discard::Discard;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet};

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "Operation::Discard",
    // "Whenever you discard a card", "whenever you discard one or more cards",
    // "when you cycle this card" (CR 701.9a, 603.2c, 702.29c-d).
    "EventSpec::Discard",
    "DiscardGrouping::Card",
    "DiscardGrouping::Player",
    "DiscardKind::Any",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "discard/5";

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The effect an operation of kind `kind` with arguments `a` lowers to, or `None` for today's arm and refusal (`super::ability::effect` asks for every op).
pub fn effect(kind: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    (kind == "Discard").then(|| cards(a).map(|d| Effect::Discard(Box::new(d))))
}

/// A `Discard` operation (CR 701.9a): each player of a set discards a number of cards.
fn cards(a: &Value) -> Result<Discard, Refusal> {
    let random = match a.get("random") {
        None | Some(Value::Null | Value::Bool(false)) => false,
        Some(Value::Bool(true)) => true,
        Some(_) => return Err(shape("discard random")),
    };
    Ok(Discard::Cards {
        players: player_set(field(a, "players"))?,
        count: number(field(a, "amount"))?,
        random,
    })
}

/// The event an `EventSpec::Discard` `ev` lowers to, or `None` for any other event (`super::ability::trigger_event`).
pub fn event(ev: &Value) -> Option<Result<TriggerEvent, Refusal>> {
    ev.get("Discard").map(discarded)
}

/// A discard event (CR 701.9a, 603.2): one trigger for each card a player of
/// the set discards, or for `grouping: Player` when `players` is `One(You)`,
/// one batched trigger (`TriggerEvent::Batch`, CR 603.2c). A cycled card is a
/// discarded card (CR 702.29a), so "cycle or discard" is the plain event
/// (CR 702.29d) and "cycle" the one that asks for the cycling cost (CR 702.29c).
/// "This card" is the source as the card to be (CR 109.2). Refused by name:
/// multi-player `DiscardGrouping::Player` (CR 603.2c) and a discard a named
/// spell or ability causes (`DiscardKind::CausedBy`).
fn discarded(a: &Value) -> Result<TriggerEvent, Refusal> {
    let batch = match field(a, "grouping").str() {
        Some("Card") => false,
        Some("Player") => true,
        g => return Err(format!("DiscardGrouping::{}", g.unwrap_or("?"))),
    };
    let cycled = match field(a, "kind").str() {
        Some("Any") => false,
        Some("Cycling") => true,
        _ => return Err("DiscardKind::CausedBy".into()),
    };
    let cards = filter(field(a, "cards"))?;
    let me = Filter::SameObject(ObjRef::Source);
    let cards = match (field(a, "source_only"), cards) {
        (Value::Bool(false), f) => f,
        (Value::Bool(true), Filter::Any) => me,
        (Value::Bool(true), f) => Filter::AllOf(vec![me, f]),
        _ => return Err(shape("discard source")),
    };
    let players = player_set(field(a, "players"))?;
    let ev = TriggerEvent::Discarded {
        players,
        cards,
        cycled,
    };
    if batch {
        // CR 603.2c: per-player batching equals whole-batch batching when the
        // trigger watches a single seat (`You`); multi-player "a player discards
        // one or more cards" needs per-player leaders not yet built in core.
        if players != PlayerSet::One(PlayerRef::You) {
            return Err("DiscardGrouping::Player".into());
        }
        return Ok(TriggerEvent::Batch(Box::new(ev)));
    }
    Ok(ev)
}

/// The zones of a scope that names every zone, in the release's order.
const EVERY_ZONE: [&str; 8] = [
    "Battlefield",
    "Graveyard",
    "Hand",
    "Library",
    "Stack",
    "Exile",
    "Command",
    "Ante",
];

/// A scope `x` of every zone around a trigger on its own card's discard,
/// "when you cycle this card" (CR 702.29c: it triggers from whatever zone the
/// cycled card is put in), or on its own card becoming plotted (CR 702.170a), as
/// that trigger with no scope: the event names the card, and the compiler lists
/// it where the discard or the plot put it. `None` for any other scope.
pub fn own_scope(x: &Value) -> Option<Result<Ability, Refusal>> {
    let inner = field(x, "ability");
    let event = field(super::args(inner), "event");
    let discarded = (event.get("Discard"))
        .is_some_and(|d| matches!(d.get("source_only"), Some(Value::Bool(true))));
    let plotted = (event.get("Object")).is_some_and(|o| {
        let of = field(o, "objects");
        field(o, "event").str() == Some("Plotted")
            && super::kind(of) == Some("SameObject")
            && super::kind(super::args(of)) == Some("Source")
    });
    let own = discarded || plotted;
    let zones = field(x, "zones").arr().unwrap_or(&[]);
    let every = zones.len() == EVERY_ZONE.len()
        && EVERY_ZONE
            .iter()
            .all(|z| zones.iter().any(|v| v.str() == Some(z)));
    if !(own && every && super::kind(inner) == Some("Triggered")) {
        return None;
    }
    if !super::null(x.get("condition")) {
        return Some(Err(shape("scoped condition")));
    }
    Some(super::ability::ability(inner))
}
