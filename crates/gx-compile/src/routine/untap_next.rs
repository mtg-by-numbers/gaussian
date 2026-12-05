//! `gx-compile::routine::untap_next`: "doesn't untap during its controller's
//! next untap step" (CR 502.3, 611.2a).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Effect::SkipNextUntap(One(o))`, `o` the source or a target | `GET c, o, #CONTROLLER`; `DESIGNATE o, #OBJ_SKIP_UNTAP, c` | 502.3, 608.2h |
//! | any other set | refused `engine:untap next set` | |
//!
//! The engine keeps a one-shot "skip untapping it" mark per seat on the
//! permanent (`gx-core::exec::status`, the mark exert writes, CR 701.43a): the
//! seat's next untap step leaves it tapped and uses the mark up. The seat is
//! the object's controller as the instruction resolves (CR 608.2h). A gone
//! object has no controller and nothing is marked (CR 608.2b).

use super::{Refusal, Text, resolve_obj};
use gx_ir::filter::{ObjRef, ObjSet};
use gx_prog::filter::prop;

/// The `DESIGNATE` object id of the per-seat "skip the next untap" mark:
/// `gx-core::control::combat::require::OBJ_EXERT` (CR 701.43a), held equal by
/// `gx-scenario`'s `skip_untap_id_is_the_engine_one` test.
pub const OBJ_SKIP_UNTAP: u8 = 14;

/// Compiles `Effect::SkipNextUntap(s)`.
pub(super) fn line(s: &ObjSet, t: &mut Text<'_>) -> Result<(), Refusal> {
    let ObjSet::One(o @ (ObjRef::Source | ObjRef::Target(_))) = s else {
        return Err("engine:untap next set".into());
    };
    let o = resolve_obj(*o, t)?;
    let c = t.reg()?;
    t.lines
        .push(format!("GET r{c}, {o}, #{}", prop::CONTROLLER));
    // Scoped wrong compile (CR 502.3): the mark names no seat's untap step.
    if crate::toggle::on("untap-next-unmarked") {
        return Ok(());
    }
    t.lines
        .push(format!("DESIGNATE {o}, #{OBJ_SKIP_UNTAP}, r{c}"));
    Ok(())
}
