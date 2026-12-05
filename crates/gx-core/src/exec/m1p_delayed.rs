//! `gx-core::exec` the M1P-17 lane's op: seam stub (M1P-0a). The lane
//! fills [`Exec::m1p_delayed_step`]; until then its op ends the routine
//! `Unsupported`.
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is `route`.

use gx_prog::op::Opcode;

use super::super::{Exec, ExecError};
use super::At;

impl Exec<'_> {
    /// The M1P-17 op `op`: not built.
    #[allow(dead_code)]
    pub(super) fn m1p_delayed_step(
        &mut self,
        _at: &At<'_, '_>,
        op: Opcode,
    ) -> Result<(), ExecError> {
        Err(ExecError::Unsupported(op))
    }
}
