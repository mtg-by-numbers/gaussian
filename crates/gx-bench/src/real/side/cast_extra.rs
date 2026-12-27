//! Side table `CAST_EXTRA`: what a cost record says beyond its packed row (CR 601.2f).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_compile::layout::Row;
use gx_prog::side::CastExtra;

/// The rows of the table. No card has one yet.
pub(super) fn rows(_: &[Row]) -> Vec<(u32, CastExtra)> {
    Vec::new()
}
