//! `gx-compile::routine::prepared`: "it becomes prepared" (CR 723.3a).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Effect::Prepare(One(o))`, `o` the source or a target | `DESIGNATE o, #OBJ_PREPARED, #0` | 723.3a |
//! | any other set | refused `engine:prepare set` | |
//!
//! The engine does the rest in one batch (`gx-core::exec::prepare`): only a
//! battlefield permanent whose card has a prepare spell gains the designation,
//! a prepared one changes nothing, and the copy of the spell is made in exile.

use super::{Refusal, Text, resolve_obj};
use gx_ir::filter::{ObjRef, ObjSet};

/// The `DESIGNATE` object id of the prepared designation:
/// `gx-core::control::combat::require::OBJ_PREPARED`, held equal by
/// `gx-scenario`'s `prepared_id_is_the_engine_one` test.
pub const OBJ_PREPARED: u8 = 18;

/// Compiles `Effect::Prepare(s)`.
pub(super) fn line(s: &ObjSet, t: &mut Text<'_>) -> Result<(), Refusal> {
    let ObjSet::One(o @ (ObjRef::Source | ObjRef::Target(_))) = s else {
        return Err("engine:prepare set".into());
    };
    let o = resolve_obj(*o, t)?;
    // Scoped wrong compile (CR 723.3a): the designation is never written.
    if crate::toggle::on("prepare-compiled-undesignated") {
        return Ok(());
    }
    t.lines.push(format!("DESIGNATE {o}, #{OBJ_PREPARED}, #0"));
    Ok(())
}
