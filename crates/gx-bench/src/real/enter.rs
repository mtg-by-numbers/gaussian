//! `gx-bench::real::enter`: the real-card program's entries (CR 614.1c,
//! 614.1d, 614.12) as `Program::has_entries` and `Program::entry` of
//! [`super::RealBook`] read them.
//!
//! Each card's entry comes from its row's `gx_compile::enter::Rows`
//! (`Row.enter`). A pool card lowers one face (multi-faced layouts refuse
//! before compile), so the table is by card, its one face; `any` is "some
//! card has an entry", computed once when the program is built.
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
    /// The entries of `rows` (card id = index + 1).
    pub fn of(rows: &[Row]) -> Self {
        let by_card: Vec<Entry> = rows.iter().map(|r| r.enter.entry()).collect();
        let any = by_card.iter().any(Entry::any);
        Self { by_card, any }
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
