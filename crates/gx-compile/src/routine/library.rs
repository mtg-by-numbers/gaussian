//! `gx-compile::routine::library`: library instructions (CR 701.23, 701.22) as routine ops.
//!
//! A stub: every library effect refuses `engine:library` until the library
//! family brief fills this file (the lowering lowers none yet, so no card
//! reaches it).

use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::library::Library;

/// Compiles a library instruction `x` into `t`; refused `engine:library` for now.
pub(super) fn line(x: &Library, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let _ = (x, c, t);
    Err("engine:library".into())
}
