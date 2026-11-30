//! `gx-bench::real::casting`: the real-card program's ways to cast (CR 601.2b, 118.9, 702.34a)
//! as `Program::has_casting` and `Program::casting` of [`super::RealBook`] read them.
//!
//! Built from each row's `Row.casting` records (`gx_compile::casting`).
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
    /// The records of `rows` (card id = index + 1).
    pub fn of(rows: &[Row]) -> Self {
        let by_card: Vec<Vec<Casting>> = rows.iter().map(|r| r.casting.records.clone()).collect();
        let any = by_card.iter().any(|v| !v.is_empty());
        Self { by_card, any }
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
