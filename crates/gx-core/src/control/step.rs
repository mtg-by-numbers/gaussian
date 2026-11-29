//! `gx-core::control::step`: Step (CR 500 to 514).
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! **Stub.** The next agent writes the handler. Hook: `control::dispatch`
//! calls [`run`] whenever a `Step` frame is on top.

use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};

use super::{Ctx, Flow, FrameKind, FrameRef, StepError};

/// The `Step` frame's handler (stub: halts).
pub fn run<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    _cx: &mut Ctx<'_, J, L, G>,
    _f: FrameRef,
) -> Result<Flow, StepError> {
    Ok(Flow::Halt(FrameKind::Step))
}
