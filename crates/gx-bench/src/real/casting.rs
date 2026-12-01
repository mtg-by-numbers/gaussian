//! `gx-bench::real::casting`: the real-card program's ways to cast (CR 601.2b, 118.9, 702.34a)
//! as `Program::has_casting` and `Program::casting` of [`super::RealBook`] read them.
//!
//! Built from each row's `Row.casting` records (`gx_compile::casting`).
//!
//! Cost: built once with the program; a read is one flag or vector index.

use gx_compile::layout::Row;
use gx_prog::casting::{Casting, flag};
use gx_prog::spell::Pips;

/// The casting records of every card, by card id - 1.
pub struct Castings {
    by_card: Vec<Vec<Casting>>,
    /// The required additional mana cost of each card (`Spell::additional`).
    additional: Vec<Pips>,
    any: bool,
}

impl Castings {
    /// The records of `rows` (card id = index + 1).
    pub fn of(rows: &[Row]) -> Self {
        let by_card: Vec<Vec<Casting>> = rows.iter().map(|r| r.casting.records.clone()).collect();
        let any = by_card.iter().any(|v| !v.is_empty());
        let additional = by_card
            .iter()
            .map(|v| {
                let mut sum: Pips = [0; 8];
                for c in v.iter().filter(|c| c.flags & flag::ADDITIONAL != 0) {
                    for (s, p) in sum.iter_mut().zip(c.pips) {
                        *s = s.saturating_add(p);
                    }
                }
                sum
            })
            .collect();
        Self {
            by_card,
            additional,
            any,
        }
    }

    /// The additional mana cost of card id `card`, zero for none.
    pub fn additional(&self, card: u16) -> Pips {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.additional.get(k))
            .copied()
            .unwrap_or([0; 8])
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
