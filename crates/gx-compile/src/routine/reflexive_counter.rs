//! `gx-compile::routine::reflexive_counter`: "put a counter on this. When you
//! do, ..." (CR 122.1, 603.12): `AddCounters` on one object before a reflexive
//! trigger, performed when at least one counter arrived; `RemoveCounters`; and [`whole`], which says
//! for every instruction that names a number whether all of it was done.
//!
//! "Mill four cards. When you do" waits for four: a player who can do only a part of it does that part
//! (CR 609.3, 701.17b), and the trigger event, the whole instruction, has not happened (CR 603.12). A
//! replacement that makes it more leaves it done (CR 614.6). "If you do" asks only whether it was begun
//! (CR 118.12) and does not come here.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::effect::{Counter, Effect};
use gx_ir::filter::{ObjRef, ObjSet};
use gx_ir::flow::Cond;
use gx_ir::value::Value;

/// `AddCounters` on the source before a reflexive trigger: counters before and
/// after, at least one more (a replacement may put none; CR 122.1, 614.1a).
pub(super) fn added(
    o: ObjRef,
    k: Counter,
    e: &Effect,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let (id, obj) = (super::counter::of(k, t.st)?, super::resolve_obj(o, t)?);
    let (before, after) = (t.reg()?, t.reg()?);
    t.lines
        .push(format!("COUNT_COUNTERS r{before}, {obj}, #{id}"));
    super::line(e, c, t)?;
    t.lines
        .push(format!("COUNT_COUNTERS r{after}, {obj}, #{id}"));
    t.lines.push(format!("SUB r{before}, r{after}, r{before}"));
    t.lines.push(format!("LE r{before}, #1, r{before}"));
    t.done = Some(before);
    Ok(())
}

/// `RemoveCounters` on one object before a reflexive trigger: counters before
/// and after, requiring all `max(need, 1)` to be removed (CR 122.1, 608.2d).
pub(super) fn removed_counters(
    o: ObjRef,
    id: u8,
    count: &Value,
    e: &Effect,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let obj = super::resolve_obj(o, t)?;
    let need = super::amount(count, c, t)?;
    let (before, after, min_need) = (t.reg()?, t.reg()?, t.reg()?);
    t.lines
        .push(format!("COUNT_COUNTERS r{before}, {obj}, #{id}"));
    super::line(e, c, t)?;
    t.lines
        .push(format!("COUNT_COUNTERS r{after}, {obj}, #{id}"));
    t.lines.push(format!("SUB r{before}, r{before}, r{after}"));
    at_least(before, &need, min_need, t);
    t.done = Some(before);
    Ok(())
}

/// Whether the condition `cond` of a reflexive trigger counts what effect `i` acted on: "when you discard
/// one or more nonland cards this way" waits for one of those, not for all of the discard (CR 603.12).
pub(super) fn of_those(cond: &Cond, i: usize) -> bool {
    let Cond::Compare(Value::Count(s), ..) = cond else {
        return false;
    };
    matches!(**s, ObjSet::Moved(k) | ObjSet::MovedWhere(k, _) | ObjSet::MovedBefore(k, _) if usize::from(k) == i)
}

/// Makes `done`, the number an instruction acted on, 1 when that is all of the `n` it names (`need`,
/// compiled) and 0 when it is fewer (module doc). One of a number of one is all of it already, and
/// `some` says that the trigger waits for one of them only ([`of_those`]).
pub(super) fn whole(
    (done, some): (u8, bool),
    n: &Value,
    need: &str,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // Test-only wrong compile: a part of it is enough (CR 603.12, 609.3).
    if some || matches!(n, Value::Fixed(..=1)) || crate::toggle::on("reflexive-after-a-part") {
        return Ok(());
    }
    let least = t.reg()?;
    at_least(done, need, least, t);
    Ok(())
}

/// `done` is 1 when it is `need` or more, and 1 or more (`least` is a free register).
fn at_least(done: u8, need: &str, least: u8, t: &mut Text<'_>) {
    t.lines.push(format!("MAX r{least}, {need}, #1"));
    t.lines.push(format!("LE r{done}, r{least}, r{done}"));
}
