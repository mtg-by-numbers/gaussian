//! `gx-compile::routine::keyword_act::chosen`: `KeywordAct::CountersOnChosen`,
//! one permanent the controller chooses gets counters (CR 122.1, 608.2d, 701.71a).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `CountersOnChosen { set, counter, n }` | `COUNT rK, #f`; `LE rK, rK, #1`; `JUMP_IF rK, #one`; `CHOOSE_OBJ rS, #f, ctx.controller`; `JUMP #put`; one: `SET_OP sS, sS, #0`; `FOR_EACH_OBJ rO, #f, #put`; `SET_ADD sS, rO, #0`; `NEXT #..`; put: `FOR_EACH_IN rO, sS, #end`; `ADD_COUNTERS rO, #counter, n`; `NEXT #put` | 122.1, 608.2d |
//!
//! With two or more candidates the controller chooses one, in one pick list.
//! With one it is taken and nothing is asked, and with none nothing happens.
//! `sS` is a set register no earlier line names (`sacrifice::free_set`).
//!
//! Refusals: `engine:choose one in a batch` and `engine:choose one in a mana
//! ability` (a suspension there is not built, D4), `engine:choose one set` for
//! anything but a battlefield set, and `routine::amount`'s for `n`.

use super::super::{Compiled, Text, amount, counter, filter_ref, sacrifice::free_set};
use crate::filter::Refusal;
use gx_ir::effect::Counter;
use gx_ir::filter::{ObjSet, Zone};
use gx_ir::value::Value;

/// Compiles `KeywordAct::CountersOnChosen { set, counter: k, n }` into `t`.
pub(super) fn counters_on(
    set: &ObjSet,
    k: Counter,
    n: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if !c.adds.is_empty() {
        return Err("engine:choose one in a mana ability".into());
    }
    if t.batched {
        return Err("engine:choose one in a batch".into());
    }
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = set
    else {
        return Err("engine:choose one set".into());
    };
    let id = counter::of(k)?;
    let n = amount(n, c, t)?;
    let f = filter_ref(c, filter, t.st)?;
    let s = free_set(t, "choose one")?;
    let (few, o) = (t.reg()?, t.reg()?);
    let at = t.lines.len();
    let (one, put, end) = (at + 5, at + 9, at + 12);
    t.lines.extend([
        format!("COUNT r{few}, {f}"),
        format!("LE r{few}, r{few}, #1"),
        format!("JUMP_IF r{few}, #{one}"),
        format!("CHOOSE_OBJ r{s}, {f}, ctx.controller"),
        format!("JUMP #{put}"),
        format!("SET_OP s{s}, s{s}, #0"),
        format!("FOR_EACH_OBJ r{o}, {f}, #{put}"),
        format!("SET_ADD s{s}, r{o}, #0"),
        format!("NEXT #{}", one + 1),
        format!("FOR_EACH_IN r{o}, s{s}, #{end}"),
        format!("ADD_COUNTERS r{o}, #{id}, {n}"),
        format!("NEXT #{put}"),
    ]);
    Ok(())
}
