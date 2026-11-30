//! `gx-core::exec` mana ops beyond today's (CR 106.1, 106.12).
//!
//! A stub: [`Exec::mana_step`] takes every op no other arm routes and gives
//! [`ExecError::Unsupported`], as the dispatcher did before it existed. The
//! w11-mana brief adds its own op here (the opcode catalogue is
//! append-only) and its arm.
//!
//! Cost: none; it runs only for an op nothing else runs, which stops the
//! routine.

use gx_prog::op::Instr;
use gx_state::event::EmitStore;
use gx_view::derive::{Buffer, Source};

use super::{Exec, ExecError, Routine};

impl Exec<'_> {
    /// Runs an op no other arm routes.
    pub(super) fn mana_step<G: EmitStore + Source>(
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
