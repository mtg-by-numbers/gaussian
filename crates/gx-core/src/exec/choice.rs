//! `gx-core::exec` tests and choices inside a resolution (CR 608.2c,
//! 608.2d): the ops `TEST dst, filter, obj` and `CHOOSE_MAY dst, seat`, and
//! where a choice an op asks for ([`ExecError::Choose`]) goes.
//!
//! Stubs. Each op is [`ExecError::Unsupported`] until the flow family
//! builds it here (the same shape as `attach`), so a routine that names one
//! stops exactly as before this file existed. A `Choose` that reaches the
//! `Resolve` frame ([`resolve`]) or a mana ability's activation
//! ([`activate`]) goes to the handler of its kind's family
//! (`control::choose::kind::{FLOW, LIBRARY, MODAL}`): one function per
//! family and site, each today's refusal (`control::exec_error`), so no two
//! families write the same arm. Every other error maps as it did before.
//! A handler that suspends the resolution calls `control::resolve::suspend`
//! with the registers and `[iter, aux]` words it is handed, then pushes its
//! `Choose` frame.
//!
//! Cost: none; these ops run only when a routine names them, no compiled
//! card does yet, and the routing runs only on a run's error path.

use gx_prog::op::Instr;
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::{Buffer, Source};

use super::{Exec, ExecError, Regs, Routine};
use crate::control::choose::kind;
use crate::control::{Ctx, Flow, FrameRef, GameStore, StepError, exec_error};

impl Exec<'_> {
    /// Runs `TEST` or `CHOOSE_MAY`.
    pub(super) fn choice_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let _ = (g, d, routine, pc);
        Err(ExecError::Unsupported(ins.op))
    }
}

/// The `Resolve` frame's run stopped with `e` (`control::resolve`): a
/// `Choose` goes to its family's handler, any other error maps as before.
/// `regs` and `kept` (`[iter, aux]`) are what a suspension saves; `last`
/// is the pc an error names.
pub(crate) fn resolve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    regs: &Regs,
    kept: [u64; 2],
    last: u16,
) -> Result<Flow, StepError> {
    match e {
        ExecError::Choose {
            kind: kind::FLOW, ..
        } => flow_resolve(cx, f, e, regs, kept, last),
        ExecError::Choose {
            kind: kind::LIBRARY,
            ..
        } => library_resolve(cx, f, e, regs, kept, last),
        ExecError::Choose {
            kind: kind::MODAL, ..
        } => modal_resolve(cx, f, e, regs, kept, last),
        _ => Err(exec_error(e, last)),
    }
}

/// A mana ability's routine stopped with `e` at `pc` (`control::activate`):
/// a `Choose` goes to its family's handler, any other error maps as before.
pub(crate) fn activate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    pc: u16,
) -> Result<Flow, StepError> {
    match e {
        ExecError::Choose {
            kind: kind::FLOW, ..
        } => flow_activate(cx, f, e, pc),
        ExecError::Choose {
            kind: kind::LIBRARY,
            ..
        } => library_activate(cx, f, e, pc),
        ExecError::Choose {
            kind: kind::MODAL, ..
        } => modal_activate(cx, f, e, pc),
        _ => Err(exec_error(e, pc)),
    }
}

// ---------------------------------------------------------------- flow

/// The flow family's choice in a resolution ("you may", CR 608.2d): today's
/// refusal.
fn flow_resolve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    regs: &Regs,
    kept: [u64; 2],
    last: u16,
) -> Result<Flow, StepError> {
    let _ = (cx, f, regs, kept);
    Err(exec_error(e, last))
}

/// The flow family's choice in a mana ability's activation: today's refusal.
fn flow_activate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    pc: u16,
) -> Result<Flow, StepError> {
    let _ = (cx, f);
    Err(exec_error(e, pc))
}

// ---------------------------------------------------------------- library

/// The library family's choice in a resolution (a search's finds, a scry or
/// surveil split; CR 701.23, 701.22): today's refusal.
fn library_resolve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    regs: &Regs,
    kept: [u64; 2],
    last: u16,
) -> Result<Flow, StepError> {
    let _ = (cx, f, regs, kept);
    Err(exec_error(e, last))
}

/// The library family's choice in a mana ability's activation: today's
/// refusal.
fn library_activate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    pc: u16,
) -> Result<Flow, StepError> {
    let _ = (cx, f);
    Err(exec_error(e, pc))
}

// ---------------------------------------------------------------- modal

/// The modal family's choice in a resolution (a mode, CR 700.2a): today's
/// refusal.
fn modal_resolve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    regs: &Regs,
    kept: [u64; 2],
    last: u16,
) -> Result<Flow, StepError> {
    let _ = (cx, f, regs, kept);
    Err(exec_error(e, last))
}

/// The modal family's choice in a mana ability's activation: today's
/// refusal.
fn modal_activate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    pc: u16,
) -> Result<Flow, StepError> {
    let _ = (cx, f);
    Err(exec_error(e, pc))
}
