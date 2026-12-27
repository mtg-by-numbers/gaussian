//! Side table `PERMIT`: permissions to play cards (CR 601.3).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_compile::layout::Row;
use gx_prog::side::Permit;

/// The rows of the table. No card has one yet.
pub(super) fn rows(_: &[Row]) -> Vec<(u32, Permit)> {
    Vec::new()
}
