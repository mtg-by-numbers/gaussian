//! `gx-compile::routine::arith`: computed numbers (CR 107.1) as routine
//! operands.
//!
//! A stub: every computed number refuses `engine:arith` until the arith
//! family brief fills this file (the lowering lowers none yet, so no card
//! reaches it).

use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::arith::Expr;

/// The operand that holds the number `x` (an immediate, or a register its
/// ops in `t` compute, as `routine::amount` does for a count); refused
/// `engine:arith` for now.
pub(super) fn amount(x: &Expr, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    let _ = (x, c, t);
    Err("engine:arith".into())
}
