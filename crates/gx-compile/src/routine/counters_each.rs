//! `gx-compile::routine::counters_each`: `Effect::AddCountersEach`, counters on
//! each object of a set, as many as that object's own number (CR 122.1, 608.2f).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `AddCountersEach { on: a set, counter: k, count: n }` | `BATCH_OPEN`; per member `GET d, o, #p`, `ADD_COUNTERS o, #k, d`; `BATCH_CLOSE` | 122.1, 608.2f |
//! | the same with `count: PowerOverBase` | per member `GET d, o, #power`, `BASE_PT b, o, #0`, `SUB d, d, b`, then the counters | 208.4b |
//! | `AddCountersEach { on: the targets of one word, .. }` | the same, one arm per target register | 608.2b |
//!
//! The counters are staged in the one batch, so every number is read before the
//! first counter is put: a creature whose size depends on another's counters
//! does not see them (CR 608.2f). A target that left or became illegal leaves
//! its number register dead and gets nothing, while the others keep their own
//! (CR 608.2b); a number of zero or less puts none and no event happens
//! (CR 122.6, 107.1b).

use super::{Compiled, Text, counter, members, resolve_obj};
use crate::filter::Refusal;
use gx_ir::effect::{Counter, OwnNumber};
use gx_ir::filter::{ObjSet, Prop};

/// Compiles `AddCountersEach { on, counter: k, count: p }`.
pub(super) fn line(
    on: &ObjSet,
    k: Counter,
    n: OwnNumber,
    alone: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let id = counter::of(k, t.st)?;
    // Mutant: every object gets the power, not its own number.
    let n = if crate::toggle::on("counters-each-as-power") {
        OwnNumber::Prop(Prop::Power)
    } else {
        n
    };
    let (p, over) = match n {
        OwnNumber::Prop(p) => (p, None),
        OwnNumber::PowerOverBase => (Prop::Power, Some(t.reg()?)),
    };
    let code = super::arith::prop_code(p);
    let d = t.reg()?;
    let ops = |o: &str, lines: &mut Vec<String>| {
        lines.push(format!("GET r{d}, {o}, #{code}"));
        if let Some(b) = over {
            lines.push(format!("BASE_PT r{b}, {o}, #0"));
            lines.push(format!("SUB r{d}, r{d}, r{b}"));
        }
        lines.push(format!("ADD_COUNTERS {o}, #{id}, r{d}"));
    };
    if let Some(refs) = members::named(on) {
        if !alone {
            t.lines.push("BATCH_OPEN".into());
        }
        // Mutant: the first object's number is read once for all of them.
        let once = crate::toggle::on("counters-each-first-number");
        for (i, o) in refs.into_iter().enumerate() {
            let o = resolve_obj(o, t)?;
            if once && i > 0 {
                t.lines.push(format!("ADD_COUNTERS {o}, #{id}, r{d}"));
            } else {
                ops(&o, &mut t.lines);
            }
        }
        if !alone {
            t.lines.push("BATCH_CLOSE".into());
        }
        return Ok(());
    }
    super::each_obj::each_obj_ops(on, (alone, false, false), t, c, ops)
}
