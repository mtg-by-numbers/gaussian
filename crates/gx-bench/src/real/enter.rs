//! `gx-bench::real::enter`: the real-card program's entries (CR 614.1c,
//! 614.1d, 614.12) as `Program::has_entries`, `Program::has_entry_sizes`, `Program::entry`,
//! `Program::has_entry_grants` and `Program::entry_grants` of
//! [`super::RealBook`] read them.
//!
//! Each card's entry comes from its row's `gx_compile::enter::Rows`
//! (`Row.enter`). A pool card lowers one face (multi-faced layouts refuse
//! before compile), so the table is by card, its one face; `any` is "some
//! card has an entry" and `any_grants` is "some card has an entry grant",
//! computed once when the program is built.
//!
//! Cost: built once with the program; a read is one vector index.

use gx_compile::layout::Row;
use gx_prog::enter::{Entry, Grant};

/// The entries and entry grants of every card, by card id - 1.
pub struct Entries {
    by_card: Vec<Entry>,
    any: bool,
    any_sizes: bool,
    grants: Vec<Vec<Grant>>,
    any_grants: bool,
    any_yard_grants: bool,
    turned: Vec<Entry>,
    any_turned: bool,
}

/// Whether some entry of the table lists sizes to choose from (CR 208.2b).
fn lists_sizes(by_card: &[Entry]) -> bool {
    by_card.iter().any(Entry::chooses_size)
}

impl Entries {
    /// The entries of `rows` (card id = index + 1).
    pub fn of(rows: &[Row]) -> Self {
        let mut by_card: Vec<Entry> = rows.iter().map(|r| r.enter.entry()).collect();
        for (card, e) in (1u16..).zip(&mut by_card) {
            if let Some(w) = &mut e.with {
                w.routine = card;
            }
        }
        let any = by_card.iter().any(Entry::any);
        let any_sizes = lists_sizes(&by_card);
        let mut grants: Vec<Vec<Grant>> = rows.iter().map(|r| r.enter.grants.clone()).collect();
        for (card, list) in (1u16..).zip(&mut grants) {
            let made = list.iter_mut().filter_map(|g| g.becomes.as_mut());
            made.for_each(|(routine, _)| *routine = card);
        }
        let any_grants = grants.iter().any(|g| !g.is_empty());
        let any_yard_grants = rows.iter().any(|r| {
            !r.enter.grants.is_empty() && r.statics.iter().any(|st| st.yard && st.parts.is_empty())
        });
        let turned: Vec<Entry> = rows.iter().map(|r| r.enter.turned()).collect();
        let any_turned = turned.iter().any(Entry::any);
        Self {
            turned,
            any_turned,
            by_card,
            any,
            any_sizes,
            grants,
            any_grants,
            any_yard_grants,
        }
    }

    /// Whether some card has an entry (`Program::has_entries`).
    pub fn any(&self) -> bool {
        self.any
    }

    /// Whether some entry lists sizes (`Program::has_entry_sizes`).
    pub fn any_sizes(&self) -> bool {
        self.any_sizes
    }

    /// The entry of card id `card` (`Program::entry`).
    pub fn of_card(&self, card: u16) -> Entry {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.by_card.get(k))
            .copied()
            .unwrap_or(Entry::NONE)
    }

    /// Whether some card says what happens as it is turned face up (`Program::has_turn_entries`).
    pub fn any_turned(&self) -> bool {
        self.any_turned
    }

    /// What happens as card id `card` is turned face up (`Program::turn_entry`; CR 708.11).
    pub fn turned_of_card(&self, card: u16) -> Entry {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.turned.get(k))
            .copied()
            .unwrap_or(Entry::NONE)
    }

    /// The day and night keyword byte of card id `card`'s entry
    /// (`Program::entry_bound`), read in place: no copy of the row.
    pub fn bound_of_card(&self, card: u16) -> u8 {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.by_card.get(k))
            .map_or(Entry::NONE.bound, |e| e.bound)
    }

    /// Whether some card has an entry grant (`Program::has_entry_grants`).
    pub fn any_grants(&self) -> bool {
        self.any_grants
    }

    /// Whether some card has a graveyard-scoped entry grant
    /// (`Program::has_yard_entry_grants`; CR 113.6b, 614.1c).
    pub fn any_yard_grants(&self) -> bool {
        self.any_yard_grants
    }

    /// The entry grants of card id `card` (`Program::entry_grants`).
    pub fn grants_of_card(&self, card: u16) -> &[Grant] {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.grants.get(k))
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No compiled card lists sizes today, so the yes is shown on a row made by
    /// hand, at each place in the table and with either size.
    #[test]
    fn one_entry_that_lists_sizes_is_enough() {
        assert!(!lists_sizes(&[]));
        assert!(!lists_sizes(&[Entry::NONE; 3]));
        for at in 0..3 {
            let mut rows = [Entry::NONE; 3];
            rows[at].sizes = [Some((1, 1)), Some((5, 5))];
            assert!(lists_sizes(&rows), "row {at}");
        }
    }

    /// The in-place byte is the one the copy holds, for a card with a row, one
    /// past the table, and card id 0 (CR 702.145a).
    #[test]
    fn bound_in_place_equals_the_copied_entry() {
        let mut day = Entry::NONE;
        day.bound = gx_prog::enter::bound::DAY;
        let table = Entries {
            by_card: vec![Entry::NONE, day],
            any: true,
            any_sizes: false,
            grants: vec![Vec::new(); 2],
            any_grants: false,
            any_yard_grants: false,
            turned: vec![Entry::NONE; 2],
            any_turned: false,
        };
        for card in 0..=4 {
            assert_eq!(
                table.bound_of_card(card),
                table.of_card(card).bound,
                "card {card}"
            );
        }
        assert_eq!(table.bound_of_card(2), gx_prog::enter::bound::DAY);
    }
}
