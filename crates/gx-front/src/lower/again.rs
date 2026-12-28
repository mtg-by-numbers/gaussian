//! `gx-front::lower::again`: a static that makes another ability trigger an
//! additional time (CR 603.2d), the release's `TriggerRule::TriggersAgain`, or
//! that keeps abilities from triggering (CR 101.2, 603.2), its `DoesntTrigger`.
//!
//! The sources are the ability's source objects (`AbilityOf`), their
//! controller included; the cause, when present, lowers as a trigger event.
//! Any other trigger rule refuses by name.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::ability::trigger_event;
use super::filter::{filter, refuse};
use super::{Refusal, null, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::again::TriggersAgain;
use gx_ir::filter::Filter;

/// `Ability::TriggerRule` (the payload `x`) as [`Ability::TriggersAgain`].
pub(super) fn ability(x: &Value) -> Result<Ability, Refusal> {
    let never = match x.get("rule").and_then(Value::str) {
        Some("TriggersAgain") => false,
        Some("DoesntTrigger") => true,
        other => return Err(format!("TriggerRule::{}", other.unwrap_or("?"))),
    };
    let a = x
        .get("abilities")
        .ok_or_else(|| shape("trigger rule abilities"))?;
    let sources = if never && null(Some(a)) {
        Filter::Any
    } else {
        let Filter::AbilityOf(sources) = filter(a)? else {
            return refuse("ObjectFilter", a);
        };
        *sources
    };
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
        never,
        condition: None,
    })))
}
