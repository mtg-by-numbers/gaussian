//! Side table `TRIGGER_OTHER`: the filter over the other object of a trigger's event (CR 603.2).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_compile::layout::Row;
use gx_prog::filter::Filter;

/// The rows of the table. No card has one yet.
pub(super) fn rows(_: &[Row]) -> Vec<(u32, Filter)> {
    Vec::new()
}
