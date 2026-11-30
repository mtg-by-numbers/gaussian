//! `gx-bench::real::modal`: the real-card program's modal spells' target
//! offsets (CR 700.2a, 601.2c) as `Program::mode_targets` of
//! [`super::RealBook`] reads them.
//!
//! An empty table until the modal family fills it from each row's modes:
//! every spell answers no offsets (it is not modal).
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
    /// The offsets of `rows` (card id = index + 1): none yet.
    pub fn of(rows: &[Row]) -> Self {
        let _ = rows;
        Self {
            by_card: Vec::new(),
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
