//! `gx-core::control::turn`: Turn (CR 500 to 514).
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! **Stub.** The next agent writes the handler. Hook: `control::dispatch`
//! calls [`run`] whenever a `Turn` frame is on top. The `Game` frame pushes
//! each `Turn` at pc 0 with `turn_no` (the plan's number after this turn's
//! `TurnBegin`), `active` and flags bit 0 (an extra turn, CR 500.7). The
//! handler emits `TurnBegin` (flags bit 0 for an extra turn), walks the turn
//! plan by pushing `Step` frames, and pops itself when the turn ends; `Game`
//! then pushes the next turn.

use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};

use super::{Ctx, Flow, FrameKind, FrameRef, StepError};

/// The `Turn` frame's handler (stub: halts).
pub fn run<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    _cx: &mut Ctx<'_, J, L, G>,
    _f: FrameRef,
) -> Result<Flow, StepError> {
    Ok(Flow::Halt(FrameKind::Turn))
}
