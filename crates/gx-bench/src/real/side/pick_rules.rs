//! Side table `PICK_RULES`: rules over picks made together (CR 601.2c, 603.3d).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::ABILITIES;
use super::super::windows::trigger_routine;
use gx_compile::layout::Row;
use gx_prog::side::{self, PickRules};

/// The rows of the table: the spells, activated and triggered abilities whose targets a player
/// other than their controller chooses.
pub(super) fn rows(cards: &[Row]) -> Vec<(u32, PickRules)> {
    let mut out = Vec::new();
    for (card, r) in (1u16..).zip(cards) {
        let spell = r.picks.map(|p| (card, p));
        let abilities = (0u16..).zip(&r.abilities);
        let abilities = abilities.filter_map(|(i, a)| Some((ABILITIES + card * 8 + i, a.picks?)));
        let triggers = (0u8..).zip(&r.triggers);
        let triggers = triggers.filter_map(|(i, t)| Some((trigger_routine(card, i)?, t.picks?)));
        let of = spell.into_iter().chain(abilities).chain(triggers);
        out.extend(of.map(|(routine, p)| (side::key(routine, 0, 0), p)));
    }
    out
}
