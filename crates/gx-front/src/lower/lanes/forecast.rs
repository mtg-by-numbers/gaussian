//! `gx-front::lower::lanes::forecast`: forecast (CR 702.57a, 702.57b).
//!
//! "Forecast — [cost], Reveal this card from your hand: [effect]" is an
//! activated ability that works from the hand, which the release already
//! scopes to the hand. This lane lowers its two keyword-only parts to what
//! exists: the cost "Reveal this card from your hand" is one
//! [`CostPart::Behold`] of the source itself (the engine's behold reveals a
//! card of the payer's hand to every player and moves nothing), and the
//! `Forecast` keyword in the limits is [`ActCond::YourUpkeep`] (the card's
//! owner is the activator, so their upkeep, CR 702.57b) with once each turn.
//! Any other reveal cost, count or filter keeps its refusal.
//!
//! Left out: the card stays revealed in its owner's hand until it leaves the
//! hand or the upkeep ends (CR 702.57b); the reveal is made as the cost is
//! paid and nothing keeps it revealed after.
//!
//! Wrong compiles sit behind `gx_front::toggle` for the scenario mutants.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{args, empty, kind, null};
use crate::toggle;
use gx_ir::ability::{ActCond, Limits};
use gx_ir::cost::CostPart;
use gx_ir::filter::{Filter, ObjRef};

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["ActivatedKeyword::Forecast"];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    limits: Some(limits),
    cost_part: Some(cost_part),
    ..Hooks::NONE
};

/// The limits of a forecast ability (CR 702.57b), else `None`.
fn limits(l: &Value) -> Answer<Limits> {
    let flag = |k: &str, want: bool| matches!(l.get(k), Some(Value::Bool(b)) if *b == want);
    let shaped = l.get("keyword").and_then(Value::str) == Some("Forecast")
        && null(l.get("condition"))
        && null(l.get("activators"))
        && empty(l.get("modifiers"))
        && flag("once", false)
        && flag("once_each_turn", true)
        && flag("sorcery", false);
    shaped.then(|| {
        Ok(Limits {
            // Wrong compile: any time its owner has priority.
            cond: (!toggle::on("forecast-any-time")).then_some(ActCond::YourUpkeep),
            // Wrong compile: as often as the cost can be paid.
            once_each_turn: !toggle::on("forecast-every-time"),
            ..Limits::default()
        })
    })
}

/// "Reveal this card from your hand" (CR 702.57b), else `None`.
fn cost_part(k: &str, a: &Value) -> Answer<CostPart> {
    let one = a
        .get("count")
        .and_then(|c| c.get("Exactly"))
        .is_some_and(|e| kind(e) == Some("Constant") && args(e).int() == Some(1));
    let this = a.get("filter").is_some_and(|f| {
        kind(f) == Some("SameObject") && kind(args(f)) == Some("Source")
    });
    let ok = k == "Reveal" && one && this && matches!(a.get("random"), Some(Value::Bool(false)));
    ok.then_some(Ok(CostPart::Behold(Filter::SameObject(ObjRef::Source))))
}
