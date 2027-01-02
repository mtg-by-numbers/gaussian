//! `gx-front::lower::lanes::m1_s11`: the M1S-11 lane's lowering, "exile
//! [an object] until this leaves the battlefield" (CR 610.3).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `ReturnAfter { objects: Transition(After, r), duration: WhileOnBattlefield(Source) }` | `Effect::ReturnAfter { objects: Moved(i), until: Leaves(Source) }` | 610.3 |
//! | the same of a duration `UntilEvent(e)` | `until` is `e`, as the reader of trigger events has it | 610.3, 603.2 |
//!
//! The release states the exile as a `Move` to exile with result `r`, then a
//! `ReturnAfter` naming that move's moved objects. `m1_thisway` resolves the
//! `Transition` to the mover's effect index (an exile read only by this
//! return); this lane lowers the return. Its `WhileOnBattlefield` duration
//! elsewhere is for its reader to refuse. Any other duration or object refuses `shape:return after`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::filter::set;
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::event::trigger_event;
use crate::lower::{Refusal, kind, shape};
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::Effect;
use gx_ir::filter::ObjSet;

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    ..Hooks::NONE
};

/// The event that ends the duration `d` (CR 610.3): the source leaves the battlefield, or one
/// the release states as it states the event of a triggered ability.
fn until(d: &Value) -> Result<TriggerEvent, Refusal> {
    if let Some(e) = d.get("UntilEvent") {
        return trigger_event(e);
    }
    let source = d.get("WhileOnBattlefield").and_then(kind) == Some("Source");
    source
        .then(TriggerEvent::source_leaves)
        .ok_or_else(|| shape("return after"))
}

/// `ReturnAfter` the event of its duration, of the objects an earlier exile moved; `None` for every other operation.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    (k == "ReturnAfter").then(|| {
        let until = Box::new(until(a.get("duration").unwrap_or(&Value::Null))?);
        match set(a.get("objects").unwrap_or(&Value::Null))? {
            objects @ ObjSet::Moved(_) => Ok(Effect::ReturnAfter { objects, until }),
            _ => Err(shape("return after")),
        }
    })
}
