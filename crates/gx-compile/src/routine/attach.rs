//! `gx-compile::routine::attach`: "attach" as an instruction (CR 701.3a).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Effect::Attach { what, to }`, neither the event's object | `ATTACH_TO what, to` | 701.3a |
//! | either one `ObjRef::EventSubject`, in a trigger body | `FOR_EACH_OBJ m, #group, #end`; `ATTACH_TO` with `m` in its place; `NEXT` | 603.2, 608.2h |
//! | `EventSubject` outside a trigger | refused `engine:event subject outside a trigger` | 603.2 |
//!
//! `ATTACH_TO` (`gx-core::exec::attach`) does nothing when either object is
//! gone from the battlefield, when the host is one the object cannot be
//! attached to (701.3b) or when it is already attached there (701.3c). The
//! event's object is the one member of the trigger's event group, so a
//! member that left is a dead reference and nothing is attached.

use super::{Compiled, Refusal, Text, event_group_filter_ref, resolve_obj};
use gx_ir::effect::Effect;
use gx_ir::filter::ObjRef;

/// Compiles `Effect::Attach { what, to }`.
pub(super) fn line(
    what: ObjRef,
    to: ObjRef,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // Scoped wrong compile (CR 701.3a): the attachment goes to the source.
    let to = if crate::toggle::on("attach-to-source") {
        ObjRef::Source
    } else {
        to
    };
    if what != ObjRef::EventSubject && to != ObjRef::EventSubject {
        let (a, b) = (resolve_obj(what, t)?, resolve_obj(to, t)?);
        t.lines.push(format!("ATTACH_TO {a}, {b}"));
        return Ok(());
    }
    if !t.trigger {
        return Err("engine:event subject outside a trigger".into());
    }
    let group = event_group_filter_ref(c);
    let member = t.reg()?;
    let operand = |o: ObjRef, t: &mut Text<'_>| match o {
        ObjRef::EventSubject => Ok(format!("r{member}")),
        o => resolve_obj(o, t),
    };
    let (a, b) = (operand(what, t)?, operand(to, t)?);
    let head = t.lines.len();
    t.lines.push(String::new());
    t.lines.push(format!("ATTACH_TO {a}, {b}"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.lines.len();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{member}, {group}, #{end}");
    }
    Ok(())
}

/// The `Attach` and `DelayedTrigger` instructions, split out of `line` to keep
/// it under the lint's length limit; any other effect is not routed here.
pub(super) fn later(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match e {
        Effect::DelayedTrigger(d) => super::delayed_trigger::line(d, c, t),
        Effect::Attach { what, to } => line(*what, *to, c, t),
        Effect::LookAtRandomInHand { player, n } => super::m1p::look::random_hand(player, *n, c, t),
        _ => Err("compile:effect routed to attach::later".into()),
    }
}
