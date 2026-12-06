//! `gx-front::lower::lanes::m1_s11`: the M1S-11 lane's lowering, "exile
//! [an object] until this leaves the battlefield" (CR 610.3).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `ReturnAfter { objects: Transition(After, r), duration: WhileOnBattlefield(Source) }` | `Effect::ReturnAfter { objects: Moved(i), until: Source }` | 610.3 |
//!
//! The release states the exile as a `Move` to exile with result `r`, then a
//! `ReturnAfter` naming that move's moved objects. `m1_thisway` resolves the
//! `Transition` to the mover's effect index (an exile read only by this
//! return); this lane lowers the return. Its `WhileOnBattlefield` duration is
//! not a duration the shared lowering reads, so [`exempt`] spares it inside an
//! ability holding such a return, and nowhere else. Any other duration or
//! object refuses `shape:return after`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::filter::set;
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{args, kind, shape};
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjRef, ObjSet};

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["Operation::ReturnAfter"];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// Whether `d` is `WhileOnBattlefield(Source)`: "until this leaves the
/// battlefield" (CR 610.3).
fn while_source(d: &Value) -> bool {
    d.get("WhileOnBattlefield")
        .is_some_and(|w| kind(w) == Some("Source"))
}

/// `ReturnAfter` until the source leaves the battlefield, of the objects an
/// earlier exile moved; `None` for every other operation.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k != "ReturnAfter" {
        return None;
    }
    if !while_source(a.get("duration").unwrap_or(&Value::Null)) {
        return Some(Err(shape("return after")));
    }
    Some(match set(a.get("objects").unwrap_or(&Value::Null)) {
        Ok(objects @ ObjSet::Moved(_)) => Ok(Effect::ReturnAfter {
            objects,
            until: ObjRef::Source,
        }),
        Ok(_) => Err(shape("return after")),
        Err(e) => Err(e),
    })
}

/// `Duration::WhileOnBattlefield` inside an ability that holds a return until
/// its source leaves (CR 610.3): the return reads it.
fn exempt(a: &Value, k: &str) -> bool {
    k == "Duration::WhileOnBattlefield" && holds_return(a)
}

/// Whether `v` holds a `ReturnAfter` operation whose duration is
/// `WhileOnBattlefield(Source)`.
fn holds_return(v: &Value) -> bool {
    match v {
        Value::Obj(m) => {
            (kind(v) == Some("ReturnAfter")
                && while_source(args(v).get("duration").unwrap_or(&Value::Null)))
                || m.iter().any(|(_, x)| holds_return(x))
        }
        Value::Arr(xs) => xs.iter().any(holds_return),
        _ => false,
    }
}
