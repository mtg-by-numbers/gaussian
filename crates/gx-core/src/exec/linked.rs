//! `gx-core::exec` `LINKED_SET` (CR 607.2a): seam stub (CORE-1). The CORE-2
//! lane fills [`Exec::linked_set_step`]; until then the op ends the routine
//! `Unsupported`.
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is `route`.

use gx_prog::op::Opcode;

use super::super::{Exec, ExecError};
use super::At;

impl Exec<'_> {
    /// `LINKED_SET`: not built.
    pub(super) fn linked_set_step(&mut self, _at: &At<'_, '_>) -> Result<(), ExecError> {
        Err(ExecError::Unsupported(Opcode::LinkedSet))
    }
}
