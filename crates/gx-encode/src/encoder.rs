//! `gx-encode::encoder`: the encoder contract.
//!
//! Design: [22-encoders.md](../../../docs/hld/22-encoders.md) ("The
//! contract"); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! A [`SeatEncoder`] reads one seat's [`SeatView`] and nothing else; a
//! [`HiddenEncoder`] reads the whole [`Board`] and is never resolved for a
//! seat. Both write into storage the caller owns, sized from the
//! [`Schema`]: the state into [`Out`] (every block at its maximum row
//! count, plus one row count per block), a decision's actions into one
//! option row each. Neither allocates; a buffer below the schema's size is
//! a typed [`EncodeError`], never a panic or a truncation.
//!
//! What an encode writes: each block's row count and the cells of the rows
//! it counts, and every cell past a block's count is 0 afterwards, so the
//! whole buffer is a function of the view alone, whatever was encoded into
//! it before. The cheap way, [`Out::set_rows`]: the buffer's row counts are
//! the last encode's, so only the rows between the new count and the old
//! one are zeroed. A fresh buffer is all zero (cells and counts). An option
//! encode writes exactly the rows it returns; a reader reads that many.
//! A seat encoder refuses a decision its seat does not answer
//! ([`EncodeError::NotAnswerer`], from [`SeatView::options`]) and writes
//! no option row.

use crate::schema::Schema;
use crate::view::{Board, Pending, SeatView};

/// Why an encode wrote nothing usable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncodeError {
    /// The cell buffer is smaller than the schema needs.
    CellsTooSmall {
        /// Cells needed.
        need: usize,
        /// Cells given.
        have: usize,
    },
    /// The row-count buffer is shorter than the schema's block count.
    RowsTooSmall {
        /// Entries needed.
        need: usize,
        /// Entries given.
        have: usize,
    },
    /// The view holds more rows for a block than its bound (a capacity
    /// stall, counted by the caller).
    Capacity {
        /// The block's index (the option block is `blocks.len()`).
        block: usize,
    },
    /// The decision is another seat's: a seat's encoding never holds
    /// another seat's legal list (22 "The contract").
    NotAnswerer {
        /// The seat that answers it.
        answerer: u8,
        /// The viewing seat.
        seat: u8,
    },
}

/// Caller-owned storage for one state encode.
pub struct Out<'a> {
    /// Cells: at least [`Schema::cells`].
    pub cells: &'a mut [i32],
    /// Row count per state block: at least `schema.blocks.len()`.
    pub rows: &'a mut [u16],
}

impl Out<'_> {
    /// Checks the buffers against `s`.
    pub fn check(&self, s: &Schema) -> Result<(), EncodeError> {
        if self.cells.len() < s.cells() {
            return Err(EncodeError::CellsTooSmall {
                need: s.cells(),
                have: self.cells.len(),
            });
        }
        if self.rows.len() < s.blocks.len() {
            return Err(EncodeError::RowsTooSmall {
                need: s.blocks.len(),
                have: self.rows.len(),
            });
        }
        Ok(())
    }

    /// Sets block `i`'s row count to `n` and zeroes the rows from `n` up to
    /// the count the buffer held (the last encode's; an unknown count, any
    /// value past the block's bound, reads as the bound), so every cell past
    /// the count is 0. Cost: the shrink only; nothing when the count grows.
    pub fn set_rows(&mut self, s: &Schema, i: usize, n: usize) -> Result<(), EncodeError> {
        let b = s.blocks.get(i).ok_or(EncodeError::Capacity { block: i })?;
        let max = b.rows.max();
        if n > max {
            return Err(EncodeError::Capacity { block: i });
        }
        let have = self.rows.len();
        let count = self.rows.get_mut(i).ok_or(EncodeError::RowsTooSmall {
            need: s.blocks.len(),
            have,
        })?;
        let held = usize::from(*count).min(max);
        *count = n as u16;
        if held > n {
            let w = usize::from(b.width);
            let at = s.offset(i);
            let have = self.cells.len();
            self.cells
                .get_mut(at + n * w..at + held * w)
                .ok_or(EncodeError::CellsTooSmall {
                    need: s.cells(),
                    have,
                })?
                .fill(0);
        }
        Ok(())
    }
}

/// Checks an option buffer for `n` actions against `s`.
pub fn check_options(s: &Schema, n: usize, out: &[i32]) -> Result<(), EncodeError> {
    let need = s.option_cells(n);
    if out.len() < need {
        return Err(EncodeError::CellsTooSmall {
            need,
            have: out.len(),
        });
    }
    Ok(())
}

/// An encoder over what one seat may know.
pub trait SeatEncoder {
    /// Its schema (`hidden` is false).
    fn schema(&self) -> &Schema;

    /// Encodes `v` into `out`. No allocation.
    fn encode(&self, v: &SeatView<'_>, out: &mut Out<'_>) -> Result<(), EncodeError>;

    /// Encodes every action of `p` against `v`, one option row each, in
    /// `p.codes` order, into `out`; returns the rows written (always
    /// `p.codes.len()` on success). One pass; no allocation. Reads the
    /// actions through [`SeatView::options`], which refuses a decision `v`'s
    /// seat does not answer: then nothing is written.
    fn encode_options(
        &self,
        v: &SeatView<'_>,
        p: &Pending<'_>,
        out: &mut [i32],
    ) -> Result<usize, EncodeError>;
}

/// An encoder over the whole store, hidden zones included: analysis and
/// training labels only, never a seat's input.
pub trait HiddenEncoder {
    /// Its schema (`hidden` is true).
    fn schema(&self) -> &Schema;

    /// Encodes `b` into `out` for seat `seat`'s point of view.
    fn encode(&self, b: &Board<'_>, seat: u8, out: &mut Out<'_>) -> Result<(), EncodeError>;

    /// Encodes every action of `p` against `b`, as [`SeatEncoder::encode_options`].
    fn encode_options(
        &self,
        b: &Board<'_>,
        p: &Pending<'_>,
        out: &mut [i32],
    ) -> Result<usize, EncodeError>;
}
