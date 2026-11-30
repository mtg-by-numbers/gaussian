//! `gx-core::exec` discarding cards as a player's instruction (CR 701.9): `DISCARD` whose operand is a seat.
//!
//! A stub: that form is [`ExecError::Unsupported`] until the w11-discard
//! brief builds it here (the same shape as `library`). `DISCARD` of an
//! object keeps its path in `exec.rs`.
//!
//! Cost: none; the op runs only when a routine names it, and no compiled
//! card does yet.

use gx_prog::op::Instr;
use gx_state::event::EmitStore;
use gx_view::derive::{Buffer, Source};

use super::{Exec, ExecError, Routine};

impl Exec<'_> {
    /// Runs `DISCARD` of a seat.
    pub(super) fn discard_step<G: EmitStore + Source>(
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
