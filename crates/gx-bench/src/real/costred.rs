//! `gx-bench::real::costred`: the real-card program's spell cost
//! modifiers (CR 601.2f, 118.7) as `Program::has_cost_mods` and
//! `Program::cost_mods` of [`super::RealBook`] read them.
//!
//! An empty table until the costred family fills it from each row's
//! `gx_compile::costred::Rows`: every face answers no modifier.
//!
//! Cost: built once with the program; a read is one vector index.

use gx_compile::layout::Row;
use gx_prog::costmod::CostMod;

/// The cost modifiers of every card, by card id - 1.
pub struct CostMods {
    by_card: Vec<Vec<CostMod>>,
    any: bool,
}

impl CostMods {
    /// The cost modifiers of `rows` (card id = index + 1): none yet.
    pub fn of(rows: &[Row]) -> Self {
        let _ = rows;
        Self {
            by_card: Vec::new(),
            any: false,
        }
    }

    /// Whether some card has a cost modifier (`Program::has_cost_mods`).
    pub fn any(&self) -> bool {
        self.any
    }

    /// The cost modifiers of card id `card` (`Program::cost_mods`).
    pub fn of_card(&self, card: u16) -> &[CostMod] {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.by_card.get(k))
            .map_or(&[], Vec::as_slice)
    }
}
