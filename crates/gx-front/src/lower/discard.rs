//! `gx-front::lower::discard`: the discard lowering family: discarding cards, as an instruction and as a trigger event (CR 701.9, 603.2).
//!
//! A stub that lowers nothing: [`KINDS`] is empty and every hook returns
//! `None`, so each caller keeps today's path and today's refusal. The
//! discard family brief fills it and bumps [`VERSION`] (only its own: the
//! cache key hashes every family's, `super::families::key`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Refusal;
use crate::json::Value;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::Effect;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "discard/0";

/// The effect an operation of kind `kind` with arguments `a` lowers to, or `None` for today's arm and refusal (`super::ability::effect` asks for every op).
pub fn effect(kind: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    let _ = (kind, a);
    None
}

/// The event an `EventSpec::Discard` `ev` lowers to, or `None` for today's `EventSpec::<kind>` refusal (`super::ability::trigger_event`).
pub fn event(ev: &Value) -> Option<Result<TriggerEvent, Refusal>> {
    let _ = ev;
    None
}
