//! `gx-core::control::priority`: Priority, pass counter, apply_run (CR 117, 732).
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! **Stub.** The next agent writes the handler, its resume and its
//! enumerator. Hooks: `control::dispatch` calls [`run`] when a `Priority`
//! frame is on top; `control::apply` calls [`resume`] with the chosen action
//! code; `legal::enumerate` calls [`enumerate`] for both `fill` and `nth`.

use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};

use super::{Ctx, Decision, DecisionKind, Flow, FrameKind, FrameRef, StepError};
use crate::legal::{Sink, class, code};

/// The `Priority` frame's handler (stub: halts).
pub fn run<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    _cx: &mut Ctx<'_, J, L, G>,
    _f: FrameRef,
) -> Result<Flow, StepError> {
    Ok(Flow::Halt(FrameKind::Priority))
}

/// Answers a priority decision (stub: unbuilt).
pub fn resume<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    _cx: &mut Ctx<'_, J, L, G>,
    _f: FrameRef,
    _d: Decision,
    _action: u32,
) -> Result<(), StepError> {
    Err(StepError::Unbuilt(FrameKind::Priority))
}

/// The priority decision's legal list in canonical order (stub: pass only,
/// which is always entry 0, CR 117.3d).
pub fn enumerate<G: EmitStore>(_g: &mut G, _f: FrameRef, kind: DecisionKind, sink: &mut Sink) {
    if kind == DecisionKind::Priority {
        sink.push(code(class::PASS, 0));
    }
}
