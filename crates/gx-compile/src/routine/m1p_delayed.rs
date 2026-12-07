//! `gx-compile::routine::m1p_delayed`: the M1P-17 lane's compile path, "return
//! [the exiled objects] to the battlefield under their owner's control at the
//! beginning of the next end step" (CR 603.7, 603.7a, 610.3, 400.7).
//!
//! The IR states it as `Move(One(o), Exile)` at effect `k`, then
//! `ReturnAtNextEndStep { set: Moved(k), under_owner: true }`. The exile
//! compiles in [`crate::routine::until::exile`] (the same `LINK` and `DELAY` an "until"
//! return writes), with this lane's record in place of the source-leaves one:
//! the engine's own return routine ([`crate::routine::until::ROUTINE`]), at the
//! `StepBegin` of any seat's end step, once ([`KEY`], [`FILTER`]).
//!
//! ```text
//! LOAD rT, o
//! EXILE rT
//! TEST rA, #in-exile, rT        ; moved to exile (no target, or a
//! JUMP_IF_NOT rA, #end          ; replacement sent it elsewhere: no return)
//! LINK rT, #UNTIL_RETURN
//! DELAY #UNTIL_RETURN, #FILTER, #KEY
//! end:
//! ```
//!
//! The record names the object the exile moved (CR 400.7: a new object that
//! left and came back is not it), and the engine's return puts it onto the
//! battlefield under its owner's control with the other returns of that step.
//! The `ReturnAtNextEndStep` itself then emits nothing ([`returned`]). Any
//! other set, an exile of the source, a batch, a return that is not under the
//! owner, or a return no exile before it serves refuses
//! `compile:return at next end step`.

use crate::filter::Refusal;
use crate::routine::Text;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::ObjSet;

/// The delayed record's subject filter: no restriction, any seat's end step
/// (`gx-view::trig_index::filter`).
pub const FILTER: u16 = 0;
/// `gx-state::event::EventKind::StepBegin`.
const STEP_BEGIN: u16 = 39;
/// `gx-core::control::step::id::END`, plus one: the key's qualifier is the
/// step number plus one.
const END_STEP: u16 = 10 + 1;
/// The delayed record's key: a `StepBegin` of the end step (kind in bits 0 to
/// 6, the qualifier in bits 8 to 15), once (bit 7, CR 603.7b).
pub const KEY: u16 = STEP_BEGIN | 1 << 7 | END_STEP << 8;

/// The refusal of a return this compile cannot serve.
const REFUSED: &str = "compile:return at next end step";

/// Bit `k` set: effect `k` is an exile a later `ReturnAtNextEndStep { Moved(k),
/// under_owner: true }` returns.
pub(crate) fn mask(b: &Body) -> u8 {
    b.effects.iter().fold(0, |m, e| match e {
        Effect::ReturnAtNextEndStep {
            set: ObjSet::Moved(k),
            under_owner: true,
        } => m | 1u8.checked_shl(u32::from(*k)).unwrap_or(0),
        _ => m,
    })
}

/// The refusal of an exile this lane cannot serve.
pub(crate) fn refused() -> Refusal {
    REFUSED.into()
}

/// The lines that make the delayed return of the object in register `m` (CR
/// 603.7a, 610.3): `LINK` it, then `DELAY` the engine's return at the next end
/// step.
pub(crate) fn record(m: u8, t: &mut Text<'_>) {
    // Test-only wrong compile: the object is never returned.
    if crate::toggle::on("next-end-return-dropped") {
        return;
    }
    // Test-only wrong compile: it returns at once, not at the next end step.
    if crate::toggle::on("next-end-returns-at-once") {
        t.lines
            .push(format!("PUT_ONTO_BATTLEFIELD r{m}, ctx.controller, #0"));
        return;
    }
    let routine = crate::routine::until::ROUTINE;
    t.lines.push(format!("LINK r{m}, #{routine}"));
    t.lines.push(format!("DELAY #{routine}, #{FILTER}, #{KEY}"));
}

/// `ReturnAtNextEndStep`: nothing more when [`crate::routine::until::exile`] compiled
/// the move it names; a refusal otherwise.
pub(crate) fn returned(e: &Effect, t: &Text<'_>) -> Result<(), Refusal> {
    match e {
        Effect::ReturnAtNextEndStep {
            set: ObjSet::Moved(k),
            under_owner: true,
        } if t.this_way.returned & 1u8.checked_shl(u32::from(*k)).unwrap_or(0) != 0 => Ok(()),
        _ => Err(refused()),
    }
}
