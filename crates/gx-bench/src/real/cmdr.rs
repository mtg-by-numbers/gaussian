//! `gx-bench::real::cmdr`: the real-card program's commander colour
//! identities (CR 903.4) as `Program::identity` of [`super::RealBook`]
//! reads them.
//!
//! Filled from each row's `identity` (`gx_compile::layout::Row::identity`,
//! which `gx_compile::cmdr::identity` fills); a card id past the table
//! answers 0.
//!
//! Cost: built once with the program; a read is one vector index.

use gx_compile::layout::Row;

/// The colour identity of every card, WUBRG bits, by card id - 1.
pub struct Identities {
    by_card: Vec<u8>,
}

impl Identities {
    /// The identities of `rows` (card id = index + 1).
    pub fn of(rows: &[Row]) -> Self {
        Self {
            by_card: rows.iter().map(|r| r.identity).collect(),
        }
    }

    /// The identity of card id `card` (`Program::identity`).
    pub fn of_card(&self, card: u16) -> u8 {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.by_card.get(k))
            .copied()
            .unwrap_or(0)
    }
}
