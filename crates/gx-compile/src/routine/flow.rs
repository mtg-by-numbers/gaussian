//! `gx-compile::routine::flow`: conditions, "if" and "you may" (CR 608.2c, 608.2d, 603.4) as routine ops.
//!
//! A stub: every flow effect refuses `engine:flow` until the flow
//! family brief fills this file (the lowering lowers none yet, so no card
//! reaches it).

use super::{Compiled, Text};
use crate::filter::{Refusal, Subtypes};
use gx_ir::effect::{Body, Effect};
use gx_prog::spell::Cond;

/// Compiles an `If`, `May` or `Intervening` effect `e` into `t`; refused `engine:flow` for now.
pub(super) fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let _ = (e, c, t);
    Err("engine:flow".into())
}

/// The trigger-time test of a triggered ability's body `b` (its leading
/// `Effect::Intervening`, CR 603.4), for `routine::trigger_cond`:
/// [`Cond::NONE`] until the flow family builds it.
pub(super) fn cond(b: &Body, st: &Subtypes) -> Result<Cond, Refusal> {
    let _ = (b, st);
    Ok(Cond::NONE)
}
