//! `gx-compile::routine::m1z_9`: `Effect::TapAnyNumber` (CR 118.12, 701.26a,
//! 608.2c): the controller taps any number of the permanents of a set as the
//! effect resolves, and the number tapped is bound for the rest of the body.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `TapAnyNumber { set, bind }` | `ADD rK, ctx.controller, #(255 << 8)`; `CHOOSE_OBJS rM, #f, rK`; `COUNT_SET rN, s0, #0`; `BATCH_OPEN`; `FOR_EACH_IN rO, s0, #end`; `TAP rO`; `NEXT`; `BATCH_CLOSE` | 118.12, 701.26a |
//!
//! "Any number" is one choice of a set: the controller picks the permanents
//! one at a time from one list of those of the set (`CHOOSE_OBJS` with a count
//! word, gx-core `exec::choice::objs`), then ends it with done; picking none
//! is legal and taps none. The set's own filter tests the untapped state when
//! the list is posed, so a tapped permanent is never offered. Register `rN` is
//! bound to `bind` ([`Value::Bound`] reads it): the count of those picked
//! (`COUNT_SET`), 0 when none. Each is tapped as the effect resolves, not as a
//! cost, so no `{T}` rule (summoning sickness, CR 302.6) applies. Only a
//! battlefield zone set compiles: any other refuses `compile:tap any number
//! set`; the picks land in `s0`, so an earlier line that names it refuses
//! `engine:tap any number beside a set register`, as does a call inside a
//! batch or a mana ability (`engine:tap any number in a batch`).

use super::sacrifice::free_set;
use super::{Compiled, Refusal, Text, filter_ref_regs, set_filter_owner};
use gx_ir::filter::{ObjSet, Zone};

/// The routine of `Effect::TapAnyNumber { set, bind }` (CR 118.12, 701.26a).
pub(super) fn line(
    set: &ObjSet,
    bind: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = set
    else {
        return Err("compile:tap any number set".into());
    };
    if set_filter_owner(set)?.event_group {
        return Err("compile:tap any number set".into());
    }
    if !c.adds.is_empty() || t.batched {
        return Err("engine:tap any number in a batch".into());
    }
    if free_set(t, "tap any number")? != 0 {
        return Err("engine:tap any number beside a set register".into());
    }
    let f = filter_ref_regs(c, filter, t)?;
    let (k, mask, n, o) = (t.reg()?, t.reg()?, t.reg()?, t.reg()?);
    // CR 608.2d (`MayForced`): skip the resolution choice altogether.
    if crate::toggle::on("split-found-choice-skipped") {
        t.lines.push("SET_OP s0, s0, #0".into());
    } else {
        let max = if crate::toggle::on("tap-any-one") {
            1u32
        } else {
            255u32
        };
        t.lines
            .push(format!("ADD r{k}, ctx.controller, #{}", max << 8));
        t.lines.push(format!("CHOOSE_OBJS r{mask}, {f}, r{k}"));
    }
    // CR 107.3f: the value the controller chooses is the number tapped.
    if crate::toggle::on("chosen-x-not-counted") {
        t.lines.push(format!("LOAD r{n}, #0"));
    } else {
        t.lines.push(format!("COUNT_SET r{n}, s0, #0"));
    }
    t.lines.push("BATCH_OPEN".into());
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("TAP r{o}"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    t.lines.push("BATCH_CLOSE".into());
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s0, #{end}");
    }
    t.bound_values.push((bind, n));
    Ok(())
}
