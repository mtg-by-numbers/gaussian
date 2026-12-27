//! Side table `PART`: the program filter of a static's scope, or of a resolving
//! effect's that is read live, beside the five tests of its part (CR 611.2c, 611.3a).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::statics::Statics;
use gx_compile::layout::Row;
use gx_prog::filter::Filter;
use gx_prog::side;

/// The rows of the table: part `k` of static routine `r` is `key(r, k, 0)`. `Statics`
/// gives the routine ids, and has refused a static of more parts than a byte numbers.
pub(super) fn rows(rows: &[Row], statics: &Statics) -> Vec<(u32, Filter)> {
    let mut out = Vec::new();
    for (card, r) in (1u16..).zip(rows) {
        for (routine, s) in (statics.grants(card).statics..).zip(&r.statics) {
            let parts = (0u8..).zip(&s.parts);
            out.extend(parts.filter_map(|(k, p)| Some((side::key(routine, k, 0), p.scope.prog?))));
        }
    }
    out.extend(super::super::effects::scopes(rows));
    out
}
