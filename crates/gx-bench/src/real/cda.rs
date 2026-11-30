//! `gx-bench::real::cda`: the real-card program's characteristic-defining abilities (CR 604.3, 613.3)
//! as `Program::has_cda` and `Program::cda` of [`super::RealBook`] read them.
//!
//! An empty table until the cda family fills it from each row's
//! `Row.statics``: no card has one.
//!
//! Cost: built once with the program; a read is one flag or vector index.

use gx_compile::layout::Row;
use gx_prog::cda::Cda;

/// The cda records of every card, by card id - 1.
pub struct Cdas {
    by_card: Vec<Vec<Cda>>,
    any: bool,
}

impl Cdas {
    /// The records of `rows` (card id = index + 1): none yet.
    pub fn of(rows: &[Row]) -> Self {
        Self {
            by_card: vec![Vec::new(); rows.len()],
            any: false,
        }
    }

    /// Whether some card has one (`Program::has_cda`).
    pub fn any(&self) -> bool {
        self.any
    }

    /// The records of card id `card` (`Program::cda`).
    pub fn of_card(&self, card: u16) -> &[Cda] {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.by_card.get(k))
            .map_or(&[], Vec::as_slice)
    }
}
