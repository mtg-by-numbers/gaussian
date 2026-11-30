//! `gx-core::exec` payments an instruction makes (CR 118.1, 608.2c): `PAY_COST`, and where a choice the payment asks for goes.
//!
//! A stub: `PAY_COST` is [`ExecError::Unsupported`] and a `Choose` of kind
//! `PAY` ([`crate::control::choose::kind::PAY`]) gives today's refusal
//! until the w11-pay brief builds them here.
//!
//! Cost: none; these run only when a routine names them, and no compiled
//! card does yet.

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::Regs;
use crate::control::{Ctx, Flow, FrameRef, GameStore, StepError, exec_error};

use gx_prog::op::Instr;
use gx_state::event::EmitStore;
use gx_view::derive::{Buffer, Source};

use super::{Exec, ExecError, Routine};

impl Exec<'_> {
    /// Runs `PAY_COST`.
    pub(super) fn pay_step<G: EmitStore + Source>(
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

/// The pay family's choice in a resolution: today's refusal.
pub(super) fn pay_resolve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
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

/// The pay family's choice in a mana ability's activation: today's refusal.
pub(super) fn pay_activate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    pc: u16,
) -> Result<Flow, StepError> {
    let _ = (cx, f);
    Err(exec_error(e, pc))
}
