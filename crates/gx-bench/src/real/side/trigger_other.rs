//! Side table `TRIGGER_OTHER`: the filter over the other object of a trigger's event (CR 603.2).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::trigger_routine;
use gx_compile::layout::Row;
use gx_prog::filter::Filter;
use gx_prog::side;
use gx_prog::spell::{Cond, TARGETED_TURN};

/// Whether a trigger of `rows` hears only the first time a permanent becomes a target in a turn
/// ([`gx_prog::spell::first_targeted`]; CR 603.2).
pub(super) fn asks_targeted(rows: &[Row]) -> bool {
    let first = |c: &Cond| c.link_id() == Some(TARGETED_TURN);
    rows.iter()
        .flat_map(|r| &r.triggers)
        .any(|t| first(&t.cond) || t.members.iter().any(first))
}

/// The rows of the table: the filter of trigger routine `r` is `key(r, 0, 0)`.
pub(super) fn rows(rows: &[Row]) -> Result<Vec<(u32, Filter)>, String> {
    let mut out = Vec::new();
    for (card, r) in (1u16..).zip(rows) {
        for (i, t) in (0u8..).zip(&r.triggers) {
            let Some(f) = t.other else { continue };
            let routine = trigger_routine(card, i)
                .ok_or_else(|| format!("no key for trigger {i} of card row {card}"))?;
            out.push((side::key(routine, 0, 0), f));
        }
    }
    Ok(out)
}
