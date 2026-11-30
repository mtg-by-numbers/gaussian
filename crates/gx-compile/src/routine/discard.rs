//! `gx-compile::routine::discard`: discarding cards (CR 701.9) as routine ops.
//!
//! A stub: every discard effect refuses `engine:discard` until the discard
//! family brief fills this file (the lowering lowers none yet, so no card
//! reaches it).

use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::discard::Discard;

/// Compiles a discard instruction `x` into `t`; refused `engine:discard` for now.
pub(super) fn line(x: &Discard, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let _ = (x, c, t);
    Err("engine:discard".into())
}
