//! `gx-compile::routine::evmember`: the event's object as an operand (CR
//! 603.2, 608.2h).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | an effect that reads `ObjRef::EventSubject`, in a trigger body | `FOR_EACH_OBJ m, #group, #end`; the effect's ops with `m` in the subject's place; `NEXT #head` | 603.2, 608.2h |
//! | `EventSubject` outside a trigger | refused `engine:event subject outside a trigger` | 603.2 |
//!
//! The event's object is the one member of the trigger's event group, so the
//! loop runs once for a single-object event. A member that left is read as it
//! last existed by the ops that take a last-known object, and an op that needs
//! a live object does nothing for a dead one. The loop holds no state of its
//! own (`NEXT` finds the member after `m` from `m`), so a body may hold loops
//! of its own and leave them by a jump.

use super::{Compiled, Refusal, Text, event_group_filter_ref};

/// Runs `body` once per member of the trigger's event group, with the
/// operand that names the member.
pub(crate) fn each(
    c: &mut Compiled,
    t: &mut Text<'_>,
    body: impl FnOnce(&mut Compiled, &mut Text<'_>, &str) -> Result<(), Refusal>,
) -> Result<(), Refusal> {
    if !t.trigger {
        return Err("engine:event subject outside a trigger".into());
    }
    let group = event_group_filter_ref(c);
    let member = t.reg()?;
    let head = t.lines.len();
    t.lines.push(String::new());
    // Scoped wrong compile (CR 603.2, 608.2h): the effect reads the source in
    // place of the event's object.
    let operand = if crate::toggle::on("event-subject-reads-source") {
        "ctx.self".to_string()
    } else {
        format!("r{member}")
    };
    body(c, t, &operand)?;
    t.lines.push(format!("NEXT #{head}"));
    let end = t.lines.len();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{member}, {group}, #{end}");
    }
    Ok(())
}

/// The register that says whether a member of the trigger's event group is on the battlefield still, the object it
/// was (CR 400.7), and passes `f`.
pub(super) fn any(
    f: &gx_ir::filter::Filter,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    super::counter_test::of_member(f)?;
    let some = t.reg()?;
    t.lines.push(format!("LOAD r{some}, #0"));
    each(c, t, |c, t, m| {
        let f = super::filter_ref(c, f, t)?;
        let one = t.reg()?;
        t.lines.push(format!("TEST r{one}, {f}, {m}"));
        super::flow::only_live(one, m, t)?;
        t.lines.push(format!("MAX r{some}, r{some}, r{one}"));
        Ok(())
    })?;
    Ok(format!("r{some}"))
}
