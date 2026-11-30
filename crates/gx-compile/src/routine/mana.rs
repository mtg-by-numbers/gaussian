//! `gx-compile::routine::mana`: mana productions beyond the fixed ones (CR 106.1) as routine ops.
//!
//! A stub: every mana effect refuses `engine:mana` until the mana
//! family brief fills this file (the lowering lowers none yet, so no card
//! reaches it).

use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::mana::ManaMore;

/// Compiles a mana production `x` into `t`; refused `engine:mana` for now.
pub(super) fn line(x: &ManaMore, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let _ = (x, c, t);
    Err("engine:mana".into())
}
