//! `gx-compile::layout::blocked`: "whenever [a creature] becomes blocked"
//! (`TriggerEvent::BecomesBlocked`; CR 509.3c).
//!
//! The row is the declaration-of-blockers row (`On::BlockersDeclared`): one
//! `Act` per attacking creature once every blocker is declared, its count of
//! blockers in the event's `c` (`gx-core::control::combat::block::send`). A
//! trigger-time [`cond::EVENT_N`] of at least one keeps the attackers nothing
//! blocked out, so the row fires once per combat for a blocked attacker,
//! however many creatures block it. The condition is tested when the event
//! occurs only (CR 603.2); the routine holds no copy of it.
//!
//! Refused: an intervening "if" or a turn limit beside it (the row has one
//! condition).

use gx_ir::ability::TriggerEvent;
use gx_prog::filter::{Filter, cmp};
use gx_prog::spell::{Cond, cond};

use crate::filter::Refusal;

/// The row's condition and extra `this` bits: for a `BecomesBlocked` event
/// the blocker count of at least one (`got`, from the earlier steps, must be
/// empty), else `got` unchanged.
pub(super) fn cond(ev: &TriggerEvent, got: (Cond, u8)) -> Result<(Cond, u8), Refusal> {
    if !matches!(ev, TriggerEvent::BecomesBlocked(_)) {
        return Ok(got);
    }
    if got.0.kind != cond::NONE || got.1 != 0 {
        return Err("engine:becomes blocked with a condition".into());
    }
    if crate::toggle::on("becomes-blocked-every-attacker") {
        return Ok(got);
    }
    Ok((
        Cond {
            kind: cond::EVENT_N,
            filter: Filter::ANY,
            cmp: cmp::GE,
            value: 1,
        },
        0,
    ))
}
