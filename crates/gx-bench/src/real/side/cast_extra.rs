//! Side table `CAST_EXTRA`: what a cost record says beyond its packed row (CR 601.2f).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_compile::layout::Row;
use gx_prog::side::{self, CAST_PARTS, CastExtra};
use gx_prog::spell::Cond;

/// The rows of the table: the records that count only while a condition holds,
/// and the records whose number the spell's routine counts.
pub(super) fn rows(cards: &[Row]) -> Vec<(u32, CastExtra)> {
    let row = |card, record, cond, amount| {
        let extra = CastExtra {
            cond,
            amount,
            parts: [None; CAST_PARTS],
        };
        (side::key(card, 0, record), extra)
    };
    (1u16..)
        .zip(cards)
        .flat_map(|(card, r)| {
            let conds = r.casting.conds.iter();
            let amount = r.casting.amount.iter().zip(r.casting.read);
            conds
                .map(move |&(record, cond)| row(card, record, cond, None))
                .chain(
                    amount
                        .map(move |((record, _), read)| row(card, *record, Cond::NONE, Some(read))),
                )
        })
        .collect()
}
