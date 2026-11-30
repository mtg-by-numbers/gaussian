//! `gx-bench::real::enter`: the real-card program's entries (CR 614.1c,
//! 614.12) as `Program::has_entries` and `Program::entry` of
//! [`super::RealBook`] read them.
//!
//! An empty table until the enter family fills it from each row's
//! `gx_compile::enter::Rows`: every face answers `Entry::NONE`.
//!
//! Cost: built once with the program; a read is one vector index.

use gx_compile::layout::Row;
use gx_prog::enter::Entry;

/// The entries of every card, by card id - 1.
pub struct Entries {
    by_card: Vec<Entry>,
    any: bool,
}

impl Entries {
    /// The entries of `rows` (card id = index + 1): none yet.
    pub fn of(rows: &[Row]) -> Self {
        let _ = rows;
        Self {
            by_card: Vec::new(),
            any: false,
        }
    }

    /// Whether some card has an entry (`Program::has_entries`).
    pub fn any(&self) -> bool {
        self.any
    }

    /// The entry of card id `card` (`Program::entry`).
    pub fn of_card(&self, card: u16) -> Entry {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.by_card.get(k))
            .copied()
            .unwrap_or(Entry::NONE)
    }
}
