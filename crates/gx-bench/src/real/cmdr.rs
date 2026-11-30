//! `gx-bench::real::cmdr`: the real-card program's commander colour
//! identities (CR 903.4) as `Program::identity` of [`super::RealBook`]
//! reads them.
//!
//! An empty table until the cmdr family fills it from each row's
//! `identity` (`gx_compile::layout::Row::identity`, which the family's
//! `gx_compile::cmdr::identity` fills): every card answers 0.
//!
//! Cost: built once with the program; a read is one vector index.

use gx_compile::layout::Row;

/// The colour identity of every card, WUBRG bits, by card id - 1.
pub struct Identities {
    by_card: Vec<u8>,
}

impl Identities {
    /// The identities of `rows` (card id = index + 1): none yet.
    pub fn of(rows: &[Row]) -> Self {
        let _ = rows;
        Self {
            by_card: Vec::new(),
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
