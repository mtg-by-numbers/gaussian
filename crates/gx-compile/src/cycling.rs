//! `gx-compile::cycling`: abilities that work from a zone other than the battlefield (CR 702.29) as the face's ability rows.
//!
//! A stub: [`row`] refuses `engine:scoped ability` until the cycling family fills this file (the lowering lowers none yet, so no card reaches it). A row it pushes into `Row.abilities` has `AbilityRow.zone` set (0 is the battlefield).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{Refusal, Subtypes};
use crate::layout::Row;
use gx_ir::scoped::Scoped;

/// Compiles a scoped ability `x` into `row`'s ability rows; refused for now.
pub fn row(x: &Scoped, st: &Subtypes, row: &mut Row) -> Result<(), Refusal> {
    let _ = (x, st, row);
    Err("engine:scoped ability".into())
}
