//! `gx-bench::real::cycling`: the real-card program's abilities that work from a hand (CR 702.29)
//! as `Program::has_hand_abilities` and `Program::hand_abilities` of [`super::RealBook`] read them.
//!
//! An empty table until the cycling family fills it from each row's
//! `Row.abilities` (`AbilityRow.zone`)`: no card has one.
//!
//! Cost: built once with the program; a read is one flag or vector index.

use gx_compile::layout::Row;

/// The hand abilities of every card, by card id - 1.
pub struct HandAbilities {
    by_card: Vec<u8>,
    any: bool,
}

impl HandAbilities {
    /// The hand abilities of `rows` (card id = index + 1): none yet.
    pub fn of(rows: &[Row]) -> Self {
        Self {
            by_card: vec![0; rows.len()],
            any: false,
        }
    }

    /// Whether some card has one (`Program::has_hand_abilities`).
    pub fn any(&self) -> bool {
        self.any
    }

    /// The hand abilities of card id `card`, a bit per ability index
    /// (`Program::hand_abilities`).
    pub fn of_card(&self, card: u16) -> u8 {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.by_card.get(k))
            .copied()
            .unwrap_or(0)
    }
}
