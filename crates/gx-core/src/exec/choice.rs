//! `gx-core::exec` tests and choices inside a resolution (CR 608.2c, 608.2d): `TEST dst, filter, obj` and `CHOOSE_MAY dst, seat`.
//!
//! A stub: each op is [`ExecError::Unsupported`] until the flow family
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
