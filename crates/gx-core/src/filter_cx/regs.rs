//! Routine registers a filter at a routine site reads. A stub until the
//! routine-site lane lands; no site calls it yet.

use gx_prog::filter::{Filter, FilterCx};

/// Fills the register values `f` reads into `fx`. Not called yet.
#[allow(dead_code)]
pub(super) fn fill(_fx: &mut FilterCx, _f: &Filter, _regs: &[u32]) {}
