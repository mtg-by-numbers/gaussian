//! `gx-front::lower::lanes::core_trig`: the CORE-5 lane's lowering. A spell a
//! player cast is countered (CR 701.6a, 603.10e): the release spells it
//! `Object { event: Countered, objects: Cast { by, from: null } }` and it lowers
//! to [`TriggerEvent::Countered`] with `players` the `by` set and `spells` any.
//! A `from` zone, an unset `by`, or any other object shape (a spell that is
//! itself the source, "when this spell is countered": its source is on the
//! stack, which the trigger index does not hold) refuses by shape. Any other
//! object event is not this lane's and keeps today's lowering.

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::player_set;
use crate::lower::{args, kind, shape};
use gx_ir::ability::TriggerEvent;
use gx_ir::filter::Filter;

/// The parser kinds this lane lowers (joined to `lower::lowered`): none new.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: the countered-spell event.
pub const HOOKS: Hooks = Hooks {
    trigger_event: Some(event),
    ..Hooks::NONE
};

/// The member `k` of object `v`, null when absent.
fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// `{"Object":{"event":"Countered",..}}`: this lane's event.
fn event(v: &Value) -> Answer<TriggerEvent> {
    let a = v.get("Object")?;
    if at(a, "event").str() != Some("Countered") {
        return None;
    }
    let objects = at(a, "objects");
    Some(match kind(objects) {
        Some("Cast") => {
            let c = args(objects);
            if !at(c, "from").is_null() {
                return Some(Err(shape("countered from")));
            }
            if at(c, "by").is_null() {
                return Some(Err(shape("countered by")));
            }
            player_set(at(c, "by")).map(|players| TriggerEvent::Countered {
                players,
                spells: Filter::Any,
            })
        }
        Some("Source" | "SameObject") => Err(shape("this spell countered")),
        _ => Err(shape("countered objects")),
    })
}
