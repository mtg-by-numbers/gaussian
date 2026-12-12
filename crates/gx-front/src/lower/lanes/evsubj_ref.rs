//! `gx-front::lower::lanes::evsubj_ref`: "that creature", the object a
//! trigger's event is about, named by an effect in the trigger's body (CR
//! 603.2, 608.2h).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `ObjectRef::EventSubject`, while the body of a single-object trigger is lowered ([`evsubj::in_body`]) | `ObjRef::EventSubject` | 603.2, 608.2h |
//! | `ObjectRef::EventSubject` anywhere else | `None`: the shared lowering's refusal | |
//!
//! The compiler reads the reference as the one member of the trigger's event
//! group (`routine::evmember`): a live member now, a member that left as it
//! last existed. Each compile site that takes it says so; the others keep
//! `engine:event subject`.

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{evsubj, kind};
use gx_ir::filter::ObjRef;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[];

/// This lane's hooks: the object reference.
pub const HOOKS: Hooks = Hooks {
    obj_ref: Some(obj_ref),
    ..Hooks::NONE
};

/// `EventSubject` inside a single-object trigger's body.
fn obj_ref(v: &Value) -> Answer<ObjRef> {
    (kind(v) == Some("EventSubject") && evsubj::in_body()).then_some(Ok(ObjRef::EventSubject))
}
