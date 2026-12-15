//! `gx-compile::routine::reflexive_counter`: "put a counter on this. When you
//! do, ..." (CR 122.1, 603.12): `AddCounters` on one object before a reflexive
//! trigger, performed when at least one counter arrived.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::effect::{Counter, Effect};
use gx_ir::filter::ObjRef;

/// `AddCounters` on the source before a reflexive trigger: counters before and
/// after, at least one more (a replacement may put none; CR 122.1, 614.1a).
pub(super) fn added(
    o: ObjRef,
    k: Counter,
    e: &Effect,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let (id, obj) = (super::counter::of(k)?, super::resolve_obj(o, t)?);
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
