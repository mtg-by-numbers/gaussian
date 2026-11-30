//! `gx-core::exec` library ops (CR 701.23, 701.22): `SEARCH`, `SCRY`, `SURVEIL` and `PUT_ONTO_BATTLEFIELD`.
//!
//! A stub: each op is [`ExecError::Unsupported`] until the library family
//! brief builds it here (the same shape as `attach`), so a routine that
//! names one stops exactly as before this file existed.
//!
//! Cost: none; these ops run only when a routine names them, and no
//! compiled card does yet.

use gx_prog::op::Instr;
use gx_state::event::EmitStore;
use gx_view::derive::{Buffer, Source};

use super::{Exec, ExecError, Routine};

impl Exec<'_> {
    /// Runs `SEARCH`, `SCRY`, `SURVEIL` or `PUT_ONTO_BATTLEFIELD`.
    pub(super) fn library_step<G: EmitStore + Source>(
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
