//! `gx-compile::routine::pay`: payments made as an instruction resolves (CR 118.1, 608.2c) as routine ops.
//!
//! A stub: every pay effect refuses `engine:pay` until the pay
//! family brief fills this file (the lowering lowers none yet, so no card
//! reaches it).

use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::pay::Pay;

/// Compiles a payment `x` into `t`; refused `engine:pay` for now.
pub(super) fn line(x: &Pay, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let _ = (x, c, t);
    Err("engine:pay".into())
}

/// The register that holds 1 when payment `n` was made, 0 otherwise (CR
/// 118.1, 608.2c), for `Cond::Paid`; refused `engine:pay` for now.
pub(super) fn cond(n: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    let _ = (n, c, t);
    Err("engine:pay".into())
}
