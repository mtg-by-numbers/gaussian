//! `gx-compile::routine::m1z_9`: `Effect::TapAnyNumber` (CR 118.12, 701.26a,
//! 608.2c): the controller taps any number of the permanents of a set as the
//! effect resolves, and the number tapped is bound for the rest of the body.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `TapAnyNumber { set, bind }` | `LOAD rN, #0`; `FOR_EACH_OBJ rO, #f, #end` over the set; `CHOOSE_MAY rM, ctx.controller`; `JUMP_IF_NOT rM, #next`; `TAP rO`; `ADD rN, rN, #1`; `NEXT` | 118.12, 701.26a |
//!
//! The controller answers yes or no for each permanent of the set in turn,
//! so any subset of it can be chosen (a choice of any number is a choice
//! of each permanent's membership) and a refusal of every one taps none.
//! The set's own filter tests the untapped state when the loop reaches a
//! permanent, so a tapped permanent is never offered. Register `rN` is bound
//! to `bind` ([`Value::Bound`] reads it): the count of those tapped, 0 when
//! none. Each is tapped as the effect resolves, not as a cost, so no `{T}`
//! rule (summoning sickness, CR 302.6) applies. Only a set of a zone (not one
//! object, not an event group) compiles: any other refuses
//! `compile:tap any number set`.

use super::{
    Compiled, Refusal, Text, emit_guards, eval_guards, filter_ref, owner_needs_live_guard,
    patch_guards, player, set_filter_owner,
};
use gx_ir::filter::ObjSet;

/// The routine of `Effect::TapAnyNumber { set, bind }` (CR 118.12, 701.26a).
pub(super) fn line(
    set: &ObjSet,
    bind: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if !matches!(set, ObjSet::Zone { .. }) {
        return Err("compile:tap any number set".into());
    }
    let zs = set_filter_owner(set)?;
    if zs.event_group {
        return Err("compile:tap any number set".into());
    }
    let owner_guard = zs
        .owner
        .as_ref()
        .is_some_and(|(p, _)| owner_needs_live_guard(p));
    let owner = match zs.owner {
        Some((p, want_eq)) => Some((player(&p, t)?, want_eq)),
        None => None,
    };
    let eval = eval_guards(&zs.guards, c, t)?;
    let f = filter_ref(c, &zs.filter, t.st)?;
    let (n, r, may) = (t.reg()?, t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{n}, #0"));
    let dead_skip = if let Some((who, _)) = owner.as_ref().filter(|_| owner_guard) {
        t.lines.push(format!("LOAD r{r}, #0"));
        t.lines.push(format!("EQ r{r}, {who}, {who}"));
        let at = t.pc();
        t.lines.push(String::new());
        Some(at)
    } else {
        None
    };
    let head = t.pc();
    // The exit is patched once the loop's length is known.
    t.lines.push(String::new());
    let skips = emit_guards(r, &zs.excluded, owner, &eval, t)?;
    t.lines.push(format!("CHOOSE_MAY r{may}, ctx.controller"));
    let no = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("TAP r{r}"));
    // CR 107.3f: the value the controller chooses is the number tapped.
    if !crate::toggle::on("chosen-x-not-counted") {
        t.lines.push(format!("ADD r{n}, r{n}, #1"));
    }
    let next = t.pc();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{r}, {f}, #{end}");
    }
    if let Some(l) = t.lines.get_mut(no) {
        *l = format!("JUMP_IF_NOT r{may}, #{next}");
    }
    if let Some(at) = dead_skip
        && let Some(l) = t.lines.get_mut(at)
    {
        *l = format!("JUMP_IF_NOT r{r}, #{end}");
    }
    patch_guards(&skips, next, t);
    t.bound_values.push((bind, n));
    Ok(())
}
