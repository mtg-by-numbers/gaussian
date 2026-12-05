//! `gx-compile::routine::m1p_combat`: the M1P-10 lane's compile path.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Effect::AddCombatAfterThis` | `ADD_COMBAT #130, ctx.controller` | 500.8, 506.1 |
//!
//! `#130` is the combat phase (`PHASE | 2`); the op adds it right after the
//! phase the turn is in when it runs (`gx-core::exec::m1p_combat`). Every
//! other IR shape of the lane refuses `engine:m1p combat not built`.

use crate::filter::Refusal;
use crate::routine::{Text, player};
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerRef;

/// The combat phase as a turn-plan entry id (`PHASE | phase::COMBAT`).
const COMBAT_PHASE: u8 = 0x80 | 2;

/// The M1P-10 lane's compile path for an IR shape it has not built.
pub(crate) fn not_built<T>() -> Result<T, Refusal> {
    Err("engine:m1p combat not built".into())
}

/// Compiles one of the lane's effects: "after this phase, there is an
/// additional combat phase" (CR 500.8), added to the controller's turn.
pub(crate) fn line(e: &Effect, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Effect::AddCombatAfterThis = e else {
        return not_built();
    };
    // Scoped wrong compile (CR 500.8): the added phase is dropped.
    if crate::toggle::on("additional-combat-dropped") {
        return Ok(());
    }
    let you = player(&PlayerRef::You, t)?;
    t.lines.push(format!("ADD_COMBAT #{COMBAT_PHASE}, {you}"));
    Ok(())
}
