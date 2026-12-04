//! `gx-core::exec` `COPY_VALUE` (CR 707.2): seam stub (CORE-1). The CORE-4
//! lane fills [`Exec::copy_value_step`]; until then the op ends the routine
//! `Unsupported`.
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is `route`.

use gx_prog::op::Opcode;

use super::super::{Exec, ExecError};
use super::At;

impl Exec<'_> {
    /// `COPY_VALUE`: not built.
    pub(super) fn copy_value_step(&mut self, _at: &At<'_, '_>) -> Result<(), ExecError> {
        Err(ExecError::Unsupported(Opcode::CopyValue))
    }
}
