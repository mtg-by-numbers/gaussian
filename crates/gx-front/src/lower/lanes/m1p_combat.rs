//! `gx-front::lower::lanes::m1p_combat`: the M1P-10 lane's lowering. Seam stub
//! (M1P-0a): the lane fills [`KINDS`] and [`HOOKS`] here and keeps its
//! lowering in this one file (a new `src` file needs a row in the shared
//! `cache::LOWER_SOURCES`); no shared lowering file changes.
//!
//! `PlayerRef::DefendingPlayerOf` of the ability's own source, as the
//! relation of a filter ("a creature defending player controls": a target
//! filter `ControlledBy(One(DefendingPlayerOf(Source)))`) lowers to
//! [`Relation::DefendingPlayerOfSource`] (CR 506.2, 508.1b). Any other
//! object of `DefendingPlayerOf` keeps its refusal.
//!
//! `Keyword { action: AdditionalPhase { phases: Combat }, actor:
//! One(AbilityController) }` ("after this phase, there is an additional
//! combat phase") lowers to [`Effect::AddCombatAfterThis`] (CR 500.8, 506.1).
//! Any other actor refuses `shape:additional phase actor`; any other phase
//! list keeps its `AddedPhases::<name>` refusal.
//!
//! "Whenever one or more creatures you control attack" (CR 508.3d, 603.2c:
//! one batch for the declaration) is the release's `Batch { count: null,
//! event: Attack { attackers, by: null, defenders: Any }, per: Whole,
//! including: null }`; it lowers to [`TriggerEvent::AttacksWith`] by any
//! player with the attackers' own filter and a minimum of one, so it fires
//! once when the first passing attacker is declared, never once per creature.
//! A batch whose `by` is set is `m1_z14`'s; a count, another `per`, an
//! `including` or another defender set keeps today's refusal.

use super::Hooks;
use crate::json::Value;
use crate::lower::filter::filter;
use crate::lower::lanes::Answer;
use crate::lower::{Refusal, args, kind};
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::Effect;
use gx_ir::filter::{PlayerSet, Relation};

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[
    "PlayerRef::DefendingPlayerOf",
    "KeywordAction::AdditionalPhase",
    "AddedPhases::Combat",
];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    relation: Some(relation),
    effect: Some(effect),
    trigger_event: Some(trigger_event),
    ..Hooks::NONE
};

/// The member `k` of object `v`, null when absent.
fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// `{"Batch":{...}}`, uncounted and whole, around an `Attack` on any
/// defender whose `by` is null: this lane's event; `None` for every other
/// event spec, which keeps today's lowering or refusal.
fn trigger_event(v: &Value) -> Answer<TriggerEvent> {
    let b = v.get("Batch")?;
    let a = at(b, "event").get("Attack")?;
    let whole = at(b, "per").str() == Some("Whole")
        && at(b, "count").is_null()
        && at(b, "including").is_null();
    if !at(a, "by").is_null() || !whole || at(a, "defenders").str() != Some("Any") {
        return None;
    }
    Some(one_or_more_attack(a))
}

/// "Whenever one or more [attackers] attack" (CR 508.3d, 603.2c): the
/// declaration in which at least one creature passing `attackers` attacks.
fn one_or_more_attack(a: &Value) -> Result<TriggerEvent, Refusal> {
    // Scoped wrong lowering (CR 508.3d): one trigger per attacking creature.
    if crate::toggle::on("attack-batch-per-attacker") {
        return Ok(TriggerEvent::Attacks(filter(at(a, "attackers"))?));
    }
    Ok(TriggerEvent::AttacksWith {
        players: PlayerSet::All,
        attackers: filter(at(a, "attackers"))?,
        min: 1,
    })
}

/// `One(DefendingPlayerOf(Source))` as a relation to the source's defending
/// player; `None` for every other player set.
fn relation(v: &Value) -> Answer<Relation> {
    if kind(v) != Some("One") {
        return None;
    }
    let p = args(v);
    if kind(p) != Some("DefendingPlayerOf") || kind(args(p)) != Some("Source") {
        return None;
    }
    Some(Ok(Relation::DefendingPlayerOfSource))
}

/// "After this phase, there is an additional combat phase" (CR 500.8): the
/// combat phase of `Keyword(AdditionalPhase)` by the ability's controller;
/// `None` for every other operation.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    let phases = a.get("action")?.get("AdditionalPhase")?.get("phases")?;
    if k != "Keyword" || phases.str() != Some("Combat") {
        return None;
    }
    let actor = a.get("actor").unwrap_or(&Value::Null);
    if kind(actor) != Some("One") || kind(args(actor)) != Some("AbilityController") {
        return Some(Err("shape:additional phase actor".into()));
    }
    Some(Ok(Effect::AddCombatAfterThis))
}
