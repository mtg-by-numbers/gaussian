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

use super::Hooks;
use crate::json::Value;
use crate::lower::lanes::Answer;
use crate::lower::{args, kind};
use gx_ir::effect::Effect;
use gx_ir::filter::Relation;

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
    ..Hooks::NONE
};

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
