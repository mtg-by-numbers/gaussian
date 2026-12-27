//! Side table `PICK_RULES`: rules over picks made together (CR 601.2c, 603.3d).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::windows::trigger_routine;
use gx_compile::layout::Row;
use gx_prog::side::{self, PickRules};

/// The rows of the table: the triggers whose targets a player other than their controller
/// chooses.
pub(super) fn rows(cards: &[Row]) -> Vec<(u32, PickRules)> {
    (1u16..)
        .zip(cards)
        .flat_map(|(card, r)| {
            (0u8..).zip(&r.triggers).filter_map(move |(i, t)| {
                Some((side::key(trigger_routine(card, i)?, 0, 0), t.picks?))
            })
        })
        .collect()
}
