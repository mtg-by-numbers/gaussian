//! `gx-front::lower::attach`: "attach" as an instruction (CR 701.3a), outside
//! equip's own ability (`mech`, CR 702.6a).
//!
//! | `Operation::Attach` | Lowers to |
//! |---|---|
//! | `attachments: One(r)`, `host: h` | `Effect::Attach { what: r, to: h }` |
//! | `attachments: Targets(i)` (one target spec) | `what: Target(i)` |
//! | `attachments: One(EventSubject)` or `host: EventSubject`, in a zone-change trigger's body | `ObjRef::EventSubject` (CR 603.2, 608.2h) |
//!
//! "When this Equipment enters, attach it to target creature you control",
//! "whenever a creature you control enters, attach this Equipment to it",
//! "attach target Aura you control to target creature". Refused by name: a
//! set of attachments (`shape:attach set`: "attach all Equipment"), the event's
//! object outside a zone-change trigger (`shape:attach event object`), and a
//! host the object references do not name (a returned object keeps its
//! `ObjectRef` refusal).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::obj_ref;
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::effect::Effect;
use gx_ir::filter::ObjRef;

/// `Operation::Attach` as an instruction; `None` for any other operation.
pub fn effect(k: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    (k == "Attach").then(|| attach(a))
}

fn attach(a: &Value) -> Result<Effect, Refusal> {
    let what = a.get("attachments").unwrap_or(&Value::Null);
    let what = match kind(what) {
        Some("One") => object(args(what))?,
        Some("Targets") => args(what)
            .int()
            .and_then(|s| u8::try_from(s).ok())
            .map(ObjRef::Target)
            .ok_or_else(|| shape("attach set"))?,
        _ => return Err(shape("attach set")),
    };
    let to = object(a.get("host").unwrap_or(&Value::Null))?;
    Ok(Effect::Attach { what, to })
}

/// One object reference, or the trigger's event object inside the body of a
/// zone-change trigger (CR 603.2: "that creature", "it").
fn object(v: &Value) -> Result<ObjRef, Refusal> {
    if kind(v) == Some("EventSubject") {
        return if super::evsubj::in_body() {
            Ok(ObjRef::EventSubject)
        } else {
            Err(shape("attach event object"))
        };
    }
    obj_ref(v)
}
