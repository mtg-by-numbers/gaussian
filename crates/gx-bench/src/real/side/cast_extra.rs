//! Side table `CAST_EXTRA`: what a cost record says beyond its packed row (CR 601.2f).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_compile::layout::Row;
use gx_prog::side::{self, CAST_PARTS, CastExtra};

/// The rows of the table: the records that count only while a condition holds.
pub(super) fn rows(cards: &[Row]) -> Vec<(u32, CastExtra)> {
    (1u16..)
        .zip(cards)
        .flat_map(|(card, r)| {
            r.casting.conds.iter().map(move |&(record, cond)| {
                let extra = CastExtra {
                    cond,
                    amount: None,
                    parts: [None; CAST_PARTS],
                };
                (side::key(card, 0, record), extra)
            })
        })
        .collect()
}
