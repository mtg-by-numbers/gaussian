//! `gx-front::lower::lanes::m1_l22`: the M1L-22 lane's lowering. Seam stub
//! (SEAM-M1): the lane fills [`KINDS`] and [`HOOKS`] here and keeps its
//! lowering in this one file (a new `src` file needs a row in the shared
//! `cache::LOWER_SOURCES`); no shared lowering file changes.

use super::Hooks;
use crate::json::Value;
use crate::lower::{Refusal, args, kind, mech};
use gx_ir::ability::Ability;
use gx_ir::change::Change;
use gx_ir::keyword::Keyword;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["RuleChange::CombatGroup", "CombatRole::BlockedAttacker"];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// "Clues you control have exalted" (CR 702.83a, 613.1f): a granted `Mechanic`
/// that lowers to the bare keyword `Exalted` (no cost, amount or filter) is the
/// layer 6 keyword grant, so the exalted trigger counts the instance (CR
/// 702.83b). `None` for any other granted payload, which keeps its refusal
/// (`super::super::grant::change`).
pub fn granted_exalted(payload: &Value) -> Option<Result<Change, Refusal>> {
    if kind(payload) != Some("Mechanic")
        || args(payload).get("mechanic").and_then(Value::str) != Some("Exalted")
    {
        return None;
    }
    Some(match mech::ability(payload)? {
        Ok(Ability::Keyword(Keyword::Exalted)) => Ok(Change::GrantKeyword(Keyword::Exalted)),
        Ok(_) => Err("Change::GrantAbility".to_owned()),
        Err(r) => Err(r),
    })
}

/// Whether `a`, the arguments of an `ObjectMatches` condition, is "the event
/// subject has a counter on it": its filter is `Counters` of no named kind,
/// greater than 0 (or at least 1). The count of one kind, or any other
/// comparison, is another test and keeps its refusal.
pub fn had_counters(a: &Value) -> bool {
    let f = a.get("filter").unwrap_or(&Value::Null);
    let c = args(f);
    let is = |k: &str| c.get(k).unwrap_or(&Value::Null);
    let at = |n| args(is("value")).int() == Some(n) && kind(is("value")) == Some("Constant");
    kind(a.get("object").unwrap_or(&Value::Null)) == Some("EventSubject")
        && kind(f) == Some("Counters")
        && c.obj().is_some_and(|p| p.len() == 3)
        && is("kind").is_null()
        && match is("comparison").str() {
            Some("Greater") => at(0),
            Some("GreaterOrEqual") => at(1),
            _ => false,
        }
}

/// The intervening "if" of the triggered ability `a` (a presentation wrapper
/// aside), when it is [`had_counters`].
fn had_counters_trigger(a: &Value) -> bool {
    match kind(a) {
        Some("WithPresentation") => args(a).get("ability").is_some_and(had_counters_trigger),
        Some("Triggered") => args(a)
            .get("intervening_if")
            .is_some_and(|c| kind(c) == Some("ObjectMatches") && had_counters(args(c))),
        _ => false,
    }
}

/// The census must not refuse the event subject or the counters filter inside
/// the one trigger whose intervening "if" is [`had_counters`]: the condition
/// lowers as a whole ([`crate::lower::flow::condition`]).
fn exempt(a: &Value, k: &str) -> bool {
    matches!(k, "ObjectRef::EventSubject" | "ObjectFilter::Counters") && had_counters_trigger(a)
}
