//! `gx-compile::routine::flow`: conditions, "if" and "you may" (CR 608.2c, 608.2d, 603.4) as routine ops.
//!
//! A stub: every flow effect refuses `engine:flow` until the flow
//! family brief fills this file (the lowering lowers none yet, so no card
//! reaches it).

use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::effect::Effect;

/// Compiles an `If`, `May` or `Intervening` effect `e` into `t`; refused `engine:flow` for now.
pub(super) fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let _ = (e, c, t);
    Err("engine:flow".into())
}
