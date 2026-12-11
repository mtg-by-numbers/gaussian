//! `gx-compile::routine::untap_next`: "doesn't untap during its controller's
//! next untap step" (CR 502.3, 611.2a).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Effect::SkipNextUntap(One(o))`, `o` the source or a target | `DESIGNATE o, #OBJ_SKIP_UNTAP, #0` | 502.3, 611.2a |
//! | any other set | refused `engine:untap next set` | |
//!
//! The engine keeps a one-shot controller-following "skip untapping it" bit on
//! the permanent (`gx-core::exec::status`, stored as `SKIP_UNTAP_BIT` in
//! `EXERT_LINK`): whichever player controls the permanent at their next untap
//! step leaves it tapped and consumes the bit (CR 502.3, 611.2a). A gone or
//! phased-out object is left unmarked (CR 608.2b, 702.26b).

use super::{Refusal, Text, resolve_obj};
use gx_ir::filter::{ObjRef, ObjSet};

/// The `DESIGNATE` object id of the controller-following "skip the next untap"
/// mark: `gx-core::control::combat::require::OBJ_SKIP_UNTAP` (CR 502.3,
/// 611.2a), held equal by `gx-scenario`'s `skip_untap_id_is_the_engine_one`
/// test.
pub const OBJ_SKIP_UNTAP: u8 = 17;

/// Compiles `Effect::SkipNextUntap(s)`.
pub(super) fn line(s: &ObjSet, t: &mut Text<'_>) -> Result<(), Refusal> {
    let ObjSet::One(o @ (ObjRef::Source | ObjRef::Target(_))) = s else {
        return Err("engine:untap next set".into());
    };
    let o = resolve_obj(*o, t)?;
    // Scoped wrong compile (CR 502.3): the mark names no seat's untap step.
    if crate::toggle::on("untap-next-unmarked") {
        return Ok(());
    }
    t.lines
        .push(format!("DESIGNATE {o}, #{OBJ_SKIP_UNTAP}, #0"));
    Ok(())
}
