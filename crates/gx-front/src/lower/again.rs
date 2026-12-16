//! `gx-front::lower::again`: a static that makes another ability trigger an
//! additional time (CR 603.2d), the release's `TriggerRule::TriggersAgain`.
//!
//! The sources are the ability's source objects (`AbilityOf`), their
//! controller included; the cause, when present, lowers as a trigger event.
//! Any other trigger rule refuses by name.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::ability::trigger_event;
use super::filter::filter;
use super::{Refusal, args, kind, null, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::again::TriggersAgain;

/// The parser kinds this family lowers.
pub const KINDS: &[&str] = &[
    "Ability::TriggerRule",
    "ObjectFilter::AbilityOf",
    "TriggerRule::TriggersAgain",
];

/// The version of this family's lowering, in the lowered-faces cache key.
pub const VERSION: &str = "again/2";

/// `Ability::TriggerRule` (the payload `x`) as [`Ability::TriggersAgain`].
pub(super) fn ability(x: &Value) -> Result<Ability, Refusal> {
    match x.get("rule").and_then(Value::str) {
        Some("TriggersAgain") => {}
        other => return Err(format!("TriggerRule::{}", other.unwrap_or("?"))),
    }
    let a = x
        .get("abilities")
        .ok_or_else(|| shape("trigger rule abilities"))?;
    if kind(a) != Some("AbilityOf") {
        return Err(format!("ObjectFilter::{}", kind(a).unwrap_or("?")));
    }
    let sources = filter(args(a))?;
    let cause = match x.get("cause") {
        // Engine point (CR 603.2d): the cause is not read.
        _ if crate::toggle::on("extra-trigger-cause-dropped") => None,
        c if null(c) => None,
        Some(c) => Some(trigger_event(c)?),
        None => None,
    };
    Ok(Ability::TriggersAgain(Box::new(TriggersAgain {
        cause,
        sources,
        condition: None,
    })))
}
