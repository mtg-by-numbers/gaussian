//! `gx-compile::routine::renowned`: "it becomes renowned" (CR 702.112b).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Effect::BecomeRenowned(One(o))`, `o` the source or a target | `DESIGNATE o, #OBJ_RENOWNED, #0` | 702.112b |
//! | any other set | refused `engine:renowned set` | |
//!
//! The engine writes the designation on a battlefield permanent only, and the
//! zone change clears it (`gx-core::exec::status`); a gone object is not marked.

use super::{Refusal, Text, resolve_obj};
use gx_ir::filter::{ObjRef, ObjSet};

/// The `DESIGNATE` object id of the renowned designation:
/// `gx-core::control::combat::require::OBJ_RENOWNED`, held equal by
/// `gx-scenario`'s `renowned_id_is_the_engine_one` test.
pub const OBJ_RENOWNED: u8 = 16;

/// Compiles `Effect::BecomeRenowned(s)`.
pub(super) fn line(s: &ObjSet, t: &mut Text<'_>) -> Result<(), Refusal> {
    let ObjSet::One(o @ (ObjRef::Source | ObjRef::Target(_))) = s else {
        return Err("engine:renowned set".into());
    };
    let o = resolve_obj(*o, t)?;
    // Scoped wrong compile (CR 702.112b): the designation is never written.
    if crate::toggle::on("renown-compiled-undesignated") {
        return Ok(());
    }
    t.lines.push(format!("DESIGNATE {o}, #{OBJ_RENOWNED}, #0"));
    Ok(())
}
