//! `gx-compile::routine::prepared`: "it becomes prepared" and "unprepared" (CR 723.3a, 723.3b).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Effect::Prepare(s)` | `DESIGNATE o, #OBJ_PREPARED, #0` for each object of `s` | 723.3a |
//! | `Effect::Unprepare(s)` | `UNDESIGNATE o, #OBJ_PREPARED` for each object of `s` | 723.3b |
//!
//! The engine does the rest in one batch (`gx-core::exec::prepare`): only a
//! battlefield permanent whose card has a prepare spell gains the designation,
//! a prepared one changes nothing, and the copy of the spell is made in exile. A
//! permanent that is not prepared has nothing to lose, and the copy of one that was ceases
//! to exist as state-based actions are checked (CR 723.3c, 704.5e).

use super::{Compiled, Refusal, Text, each_obj};
use gx_ir::filter::ObjSet;

/// The `DESIGNATE` object id of the prepared designation:
/// `gx-core::control::combat::require::OBJ_PREPARED`, held equal by
/// `gx-scenario`'s `prepared_id_is_the_engine_one` test.
pub const OBJ_PREPARED: u8 = 18;

/// Compiles `Effect::Prepare(s)`, or `Effect::Unprepare(s)` when `on` is false.
pub(super) fn line(
    s: &ObjSet,
    on: bool,
    alone: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // Scoped wrong compile (CR 723.3a): the designation is never written.
    if on && crate::toggle::on("prepare-compiled-undesignated") {
        return Ok(());
    }
    // Scoped wrong compile (CR 723.3b): the designation stays.
    if !on && crate::toggle::on("unprepare-compiled-nothing") {
        return Ok(());
    }
    each_obj(s, alone, false, t, c, |o| {
        if on {
            format!("DESIGNATE {o}, #{OBJ_PREPARED}, #0")
        } else {
            format!("UNDESIGNATE {o}, #{OBJ_PREPARED}")
        }
    })
}
