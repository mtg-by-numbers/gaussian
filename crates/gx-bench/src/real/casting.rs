//! `gx-bench::real::casting`: the real-card program's ways to cast (CR 601.2b, 118.9)
//! as `Program::has_casting` and `Program::casting` of [`super::RealBook`] read them.
//!
//! An empty table until the casting family fills it from each row's
//! `Row.casting``: no card has one.
//!
//! Cost: built once with the program; a read is one flag or vector index.

use gx_compile::layout::Row;
use gx_prog::casting::Casting;

/// The casting records of every card, by card id - 1.
pub struct Castings {
    by_card: Vec<Vec<Casting>>,
    any: bool,
}

impl Castings {
    /// The records of `rows` (card id = index + 1): none yet.
    pub fn of(rows: &[Row]) -> Self {
        Self {
            by_card: vec![Vec::new(); rows.len()],
            any: false,
        }
    }

    /// Whether some card has one (`Program::has_casting`).
    pub fn any(&self) -> bool {
        self.any
    }

    /// The records of card id `card` (`Program::casting`).
    pub fn of_card(&self, card: u16) -> &[Casting] {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.by_card.get(k))
            .map_or(&[], Vec::as_slice)
    }
}
