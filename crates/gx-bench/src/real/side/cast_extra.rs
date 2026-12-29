//! Side table `CAST_EXTRA`: what a cost record says beyond its packed row (CR 601.2f).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_compile::layout::Row;
use gx_prog::side::{self, CAST_PARTS, CastExtra};

/// The rows of the table: the records whose number the spell's routine counts.
pub(super) fn rows(cards: &[Row]) -> Vec<(u32, CastExtra)> {
    let numbers = |r: &Row| {
        r.casting
            .numbers
            .iter()
            .map(|n| n.0)
            .zip(r.casting.reads.clone())
            .collect::<Vec<_>>()
    };
    (1u16..)
        .zip(cards)
        .flat_map(|(card, r)| {
            numbers(r)
                .into_iter()
                .map(move |(record, number)| (card, record, number))
        })
        .map(|(card, record, number)| {
            let extra = CastExtra {
                number: Some(number),
                parts: [None; CAST_PARTS],
            };
            (side::key(card, 0, record), extra)
        })
        .collect()
}
