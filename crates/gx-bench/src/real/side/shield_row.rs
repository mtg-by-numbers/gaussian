//! Side table `SHIELD_ROW`: the filter rows of the replacement and prevention
//! definitions a spell or ability makes as it resolves (CR 611.2, 614.1, 615.1).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::{ABILITIES, trigger_routine};
use gx_compile::layout::Row;
use gx_prog::filter::Filter;
use gx_prog::side;

/// The rows of the table: filter `k` of the definitions routine `r` makes is
/// `key(r, 0, k)`, the routine numbered as `Replaces::created_at` reads it.
pub(super) fn rows(rows: &[Row]) -> Result<Vec<(u32, Filter)>, String> {
    let mut out = Vec::new();
    for (card, r) in (1u16..).zip(rows) {
        let mut put = |routine: Option<u16>, made: &[Filter]| {
            for (k, f) in made.iter().enumerate() {
                let (Some(routine), Ok(k)) = (routine, u8::try_from(k)) else {
                    return Err(format!("no key for filter {k} card row {card} makes"));
                };
                out.push((side::key(routine, 0, k), *f));
            }
            Ok(())
        };
        put(Some(card), &r.created_filters)?;
        for (i, a) in (0u16..).zip(&r.abilities) {
            put(
                card.checked_mul(8).map(|c| ABILITIES + c + i),
                &a.created_filters,
            )?;
        }
        for (i, t) in (0u8..).zip(&r.triggers) {
            put(trigger_routine(card, i), &t.created_filters)?;
        }
    }
    Ok(out)
}
