//! `gx-compile::routine::modal`: a modal spell's modes (CR 700.2a) as routine ops.
//!
//! A stub: every modal effect refuses `engine:modal` until the modal
//! family brief fills this file (the lowering lowers none yet, so no card
//! reaches it).

use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::modal::Modal;

/// Compiles a modal spell's modes `x` into `t`; refused `engine:modal` for now.
pub(super) fn line(x: &Modal, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let _ = (x, c, t);
    Err("engine:modal".into())
}
