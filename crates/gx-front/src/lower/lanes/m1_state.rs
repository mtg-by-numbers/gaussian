//! `gx-front::lower::lanes::m1_state`: the CHUNK-m1state lane's lowering. A
//! state trigger (CR 603.8), `EventSpec::State`, whose condition is
//! `ObjectMatches` of the ability's own source against a counters filter
//! ("when there are four or more page counters on this, ...") lowers to
//! [`TriggerEvent::State`] of that filter and `SameObject(Source)`. Any other
//! state condition refuses by name, `shape:state trigger <kind>`; the lane
//! keeps its lowering in this one file (SEAM-M1).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::filter;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::ability::TriggerEvent;
use gx_ir::filter::{Filter, ObjRef};

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["EventSpec::State"];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    trigger_event: Some(event),
    ..Hooks::NONE
};

/// Whether `v` is an `EventSpec::State` node (the counters lane's own
/// refusal of a counters filter inside an event leaves this one alone).
pub fn is_state(v: &Value) -> bool {
    matches!(v.obj(), Some([(k, _)]) if k == "State")
}

/// `{"State":{"condition":...}}` (CR 603.8): the condition names one state.
fn state(a: &Value) -> Result<TriggerEvent, Refusal> {
    let c = a.get("condition").unwrap_or(&Value::Null);
    let k = kind(c);
    if k != Some("ObjectMatches") {
        return Err(shape(&format!("state trigger {}", k.unwrap_or("?"))));
    }
    let a = args(c);
    let me = a.get("object").unwrap_or(&Value::Null);
    if kind(me) != Some("Source") || me.get("args").is_some_and(|x| !x.is_null()) {
        return Err(shape("state trigger object"));
    }
    let f = filter(a.get("filter").unwrap_or(&Value::Null))?;
    // CR 603.8: only a count of counters on the source is a state the engine
    // reads (`gx-compile::layout::statetrig`); any other filter refuses there.
    Ok(TriggerEvent::State(Filter::AllOf(vec![
        f,
        Filter::SameObject(ObjRef::Source),
    ])))
}

/// One `EventSpec`: this lane's state trigger, else the shared arms.
fn event(v: &Value) -> Answer<TriggerEvent> {
    match v.obj() {
        Some([(k, a)]) if k == "State" => Some(state(a)),
        _ => None,
    }
}
