//! `gx-front::lower::dmgtrig`: the dmgtrig lowering family: damage as a trigger event (CR 603.2, 120.1).
//!
//! A stub that lowers nothing: [`KINDS`] is empty and every hook returns
//! `None`, so each caller keeps today's path and today's refusal. The
//! dmgtrig family brief fills it and bumps [`VERSION`] (only its own: the
//! cache key hashes every family's, `super::families::key`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Refusal;
use crate::json::Value;
use gx_ir::ability::TriggerEvent;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "dmgtrig/0";

/// The event an `EventSpec` `ev` of damage lowers to, or `None` for today's `<kind>Event::<event>` refusal (`super::ability::trigger_event`).
pub fn event(ev: &Value) -> Option<Result<TriggerEvent, Refusal>> {
    let _ = ev;
    None
}
