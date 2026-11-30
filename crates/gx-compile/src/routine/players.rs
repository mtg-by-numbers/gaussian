//! `gx-compile::routine::players`: instructions done for each player (CR 608.2c, 101.4) as routine ops.
//!
//! A stub: every players effect refuses `engine:players` until the players
//! family brief fills this file (the lowering lowers none yet, so no card
//! reaches it).

use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::players::ForEach;

/// Compiles a for-each-player instruction `x` into `t`; refused `engine:players` for now.
pub(super) fn line(x: &ForEach, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let _ = (x, c, t);
    Err("engine:players".into())
}
