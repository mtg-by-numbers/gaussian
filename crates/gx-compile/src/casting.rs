//! `gx-compile::casting`: alternative and additional ways to cast a spell (CR 601.2b, 118.9) as the face's casting rows.
//!
//! A stub: [`row`] refuses `engine:casting` until the casting family fills this file (the lowering lowers none yet, so no card reaches it). `Row.casting` holds its rows.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{Refusal, Subtypes};
use gx_ir::casting::Casting;

/// A face's casting rows, in printed order.
#[derive(Clone, Debug, Default)]
pub struct Rows {}

/// Compiles a way to cast `x` into `rows`; refused for now.
pub fn row(x: &Casting, st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    let _ = (x, st, rows);
    Err("engine:casting".into())
}
