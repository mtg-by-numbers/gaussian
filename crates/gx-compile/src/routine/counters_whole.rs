//! `gx-compile::routine::counters_whole`: `Effect::CountersWhole`, the counters of
//! one kind on each object of a set doubled or all taken off (CR 701.10e, 122.1, 608.2f).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `CountersWhole { on: a set, counter: k, remove: false }` | `BATCH_OPEN`; per member `COUNT_COUNTERS d, o, #k`, `ADD_COUNTERS o, #k, d`; `BATCH_CLOSE` | 701.10e |
//! | `CountersWhole { on: a set, counter: k, remove: true }` | the same with `REMOVE_COUNTERS` | 122.1 |
//! | `CountersWhole { on, counter: EachKind, remove: true }` | per member `REMOVE_COUNTERS o, #0x200, #1`: every counter of every kind it holds | 122.1 |
//! | `CountersWhole { on, counter: EachKind, remove: false }` | per member `ADD_COUNTERS o, #0x200, #1`: one more of each kind it holds, as many as it has | 701.10e |
//!
//! The counts and the changes are staged in the one batch, so every number is read
//! before the first counter is put or removed (CR 608.2f): a member does not see the
//! counters put on another. An object that left counts none and changes nothing
//! (CR 608.2b); a count of zero stages nothing and no event happens (CR 122.6).

use super::super::{Compiled, Text, counter, members, resolve_obj};
use crate::filter::Refusal;
use gx_ir::effect::Counter;
use gx_ir::filter::ObjSet;

/// Compiles `CountersWhole { on, counter: k, remove }`.
pub(super) fn line(
    on: &ObjSet,
    k: Counter,
    remove: bool,
    alone: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if k == Counter::EachKind {
        return each_kind(on, remove, alone, c, t);
    }
    let id = counter::of(k, t.st)?;
    // Mutant: the counters are doubled, not taken off (or the reverse).
    let remove = remove != crate::toggle::on("counters-whole-flips");
    let put = if remove {
        "REMOVE_COUNTERS"
    } else {
        "ADD_COUNTERS"
    };
    // Mutant: the number is that of the +1/+1 counters, whatever the kind named.
    let seen = if crate::toggle::on("counters-whole-counts-plus-one") {
        counter::PLUS_ONE
    } else {
        id
    };
    let d = t.reg()?;
    let ops = |o: &str, lines: &mut Vec<String>| {
        lines.push(format!("COUNT_COUNTERS r{d}, {o}, #{seen}"));
        lines.push(format!("{put} {o}, #{id}, r{d}"));
    };
    if let Some(refs) = members::named(on) {
        if !alone {
            t.lines.push("BATCH_OPEN".into());
        }
        for o in refs {
            let o = resolve_obj(o, t)?;
            ops(&o, &mut t.lines);
        }
        if !alone {
            t.lines.push("BATCH_CLOSE".into());
        }
        return Ok(());
    }
    super::each_obj::each_obj_ops(on, (alone, false, false), t, c, ops)
}

/// `ADD_COUNTERS` counter-operand flag with id 0 (`gx-core::exec::EACH_KIND_COUNTER`):
/// the count multiplies what each kind the object holds has.
pub(in crate::routine) const EACH_KIND: u16 = 0x200;

/// Every kind on each member doubled (CR 701.10e).
fn each_kind(
    on: &ObjSet,
    remove: bool,
    alone: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // Mutant: one more of each kind, not as many again.
    let id = if crate::toggle::on("counters-each-kind-adds-one") {
        0
    } else {
        EACH_KIND
    };
    // Mutant: "remove all counters" doubles instead.
    let remove = remove && !crate::toggle::on("counters-remove-every-kind-adds");
    let put = if remove {
        "REMOVE_COUNTERS"
    } else {
        "ADD_COUNTERS"
    };
    let ops = |o: &str, lines: &mut Vec<String>| {
        lines.push(format!("{put} {o}, #{id}, #1"));
    };
    if let Some(refs) = members::named(on) {
        if !alone {
            t.lines.push("BATCH_OPEN".into());
        }
        for o in refs {
            let o = resolve_obj(o, t)?;
            ops(&o, &mut t.lines);
        }
        if !alone {
            t.lines.push("BATCH_CLOSE".into());
        }
        return Ok(());
    }
    super::each_obj::each_obj_ops(on, (alone, false, false), t, c, ops)
}
