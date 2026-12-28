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

use super::ability::nest::if_still_there;
use super::filter::{filter, number, player_set};
use super::lanes::m1_t4::field_mut;
use super::players::took::{node, obj};
use super::{Refusal, shape};
use crate::json::Value;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::discard::Discard;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet};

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
/// multi-player `DiscardGrouping::Player` (CR 603.2c). A discard that a spell or
/// ability causes is read as the event of [`caused`], with a condition.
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

/// A discard event `ev` that a spell or ability causes ("... causes you to discard this card"): what causes it, and
/// the discard whatever causes it. `None` for any other event.
pub fn caused(ev: &Value) -> Option<(&Value, Value)> {
    let of = ev.get("Discard")?;
    let cause = field(of, "kind").get("CausedBy")?;
    crate::fields::read(field(of, "kind"));
    let any = super::anyof::with(of, "kind", &Value::Str("Any".into()));
    Some((cause, Value::Obj(vec![("Discard".into(), any)])))
}

/// Whether the discard event `d` is of its source's own card.
fn of_its_own(d: &Value) -> bool {
    let cards = field(d, "cards");
    matches!(d.get("source_only"), Some(Value::Bool(true)))
        || (super::kind(cards) == Some("SameObject")
            && super::kind(super::args(cards)) == Some("Source"))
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
    let discarded = event.get("Discard").is_some_and(of_its_own);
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
    let Some(copy) = discarded.then(|| from_the_graveyard(inner)).flatten() else {
        return Some(super::ability::ability(inner));
    };
    let since = crate::fields::mark();
    let read = super::ability::ability(&copy);
    crate::fields::read_rewritten(since, inner, &copy);
    Some(read)
}

/// An own-discard trigger `t` that returns its card later, with the zone the move is out of. The
/// release drops "from your graveyard" of a return at the next end step: the move of the source
/// names no zone. The card may have been discarded into another zone (CR 701.9c), where it is the
/// object the trigger is about and that move does not find it. A text that says "it" names the
/// discarded card, not the source.
/// `None` when nothing in `t` is such a move.
fn from_the_graveyard(t: &Value) -> Option<Value> {
    // Wrong lowering (scenario mutant): the card comes back from any zone.
    if crate::toggle::on("own-discard-returns-from-anywhere") {
        return None;
    }
    let mut copy = t.clone();
    name_zone(&mut copy, false).then_some(copy)
}

/// Turns each move of the source in `v` that is inside a delayed trigger (`later`: `v` is) into
/// the conditional its text says, "if it is in the graveyard, move it"; whether there was one.
fn name_zone(v: &mut Value, later: bool) -> bool {
    let later = later || super::kind(v) == Some("CreateDelayedTrigger");
    if later && let Some(there) = out_of_the_graveyard(v) {
        *v = there;
        return true;
    }
    match v {
        Value::Obj(m) => m
            .iter_mut()
            .fold(false, |hit, (_, x)| name_zone(x, later) | hit),
        Value::Arr(a) => a.iter_mut().fold(false, |hit, x| name_zone(x, later) | hit),
        _ => false,
    }
}

/// The instruction `inst`, a move of the source, as the conditional a move that names its zone is
/// ([`if_still_there`]). `None` for any other value.
fn out_of_the_graveyard(inst: &Value) -> Option<Value> {
    let op = field(super::args(inst), "operation");
    let all = field(super::args(op), "objects");
    let source = super::kind(all) == Some("One") && super::kind(super::args(all)) == Some("Source");
    if !(super::kind(op) == Some("Move") && source) {
        return None;
    }
    let there = [
        ("objects", all.clone()),
        ("zone", Value::Str("Graveyard".into())),
    ];
    let query = [
        ("index", Value::Int(0)),
        ("objects", node("InZone", obj(&there))),
    ];
    let mut named = inst.clone();
    let of = field_mut(field_mut(&mut named, "args")?, "operation")?;
    *field_mut(field_mut(of, "args")?, "objects")? = node("One", node("Query", obj(&query)));
    if_still_there(&named)
}
