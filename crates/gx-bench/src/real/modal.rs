//! `gx-bench::real::modal`: the real-card program's modal spells' target
//! offsets (CR 700.2a, 601.2c) as `Program::mode_targets` of
//! [`super::RealBook`] reads them.
//!
//! One list per card, from its row's `mode_targets`: the first target index
//! of each mode, then one past the last. A spell that is not modal has an
//! empty list.
//!
//! Cost: built once with the program; a read is one vector index, made
//! only for a modal spell's mode and target stages.

use gx_compile::layout::Row;

/// The target offsets of every card's spell, by card id - 1 (a spell's
/// routine id is its card id).
pub struct Modes {
    by_card: Vec<Vec<u8>>,
}

impl Modes {
    /// The offsets of `rows` (card id = index + 1).
    pub fn of(rows: &[Row]) -> Self {
        Self {
            by_card: rows.iter().map(|r| r.mode_targets.clone()).collect(),
        }
    }

    /// The offsets of the spell whose routine is `routine`
    /// (`Program::mode_targets`).
    pub fn of_routine(&self, routine: u16) -> &[u8] {
        usize::from(routine)
            .checked_sub(1)
            .and_then(|k| self.by_card.get(k))
            .map_or(&[], Vec::as_slice)
    }
}
