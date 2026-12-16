//! What `mlp/2` adds to `mlp/1`'s graph: the two widths as data ([`Dims`])
//! and the hashed card tables ([`Table`]), with the rule that gives a card
//! its row ([`card_row`], [`option_row`]).
//!
//! **A table is an embedding.** One row per hash bucket of a card's key, one
//! `i8` a column; the row, times the table's one multiplier, is added to the
//! sums of the layer it feeds before that layer's `requant`. It is the layer
//! over a one-hot input without the multiply-adds of the zeros. A card with
//! no key (one the seat does not know, or a token) adds nothing, and a row
//! of zeros (a card never trained on) adds nothing.
//!
//! **Objects** hash the card alone. **Options** hash the card they name with
//! the option's class, ability, face and mode, so two abilities of one card
//! are two rows. Two cards may share a row; nothing detects it.

use super::front::{self, At};
use super::{FRONT, GAME_AT, OBJ, OWN};
use crate::mlp::front::PLACES;
use crate::model::Obs;
use gx_encode::Schema;
use gx_encode::rows::{LIBRARY_CARD, ROWS_2, ROWS_4};
use gx_simd::{Level, MAX_PRODUCT, ShapeError, add_row};

/// The front end of a net with a card table: front end 1's features and the
/// card keys of `rows/4`.
pub const FRONT_KEYED: u32 = 4;
/// The widest object embedding.
pub const MAX_EMB: usize = 128;
/// The widest hidden layer.
pub const MAX_HID: usize = 512;
/// The most rows of a table.
pub const MAX_ROWS: usize = 1 << 20;

/// A net's widths and its tables' rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dims {
    /// An object's embedding.
    pub emb: usize,
    /// A hidden layer.
    pub hid: usize,
    /// Rows of the objects' card table (0: none).
    pub cards: usize,
    /// Rows of the options' card table (0: none).
    pub opts: usize,
}

impl Dims {
    /// `mlp/1`'s: 32 and 64, no table.
    pub const V1: Dims = Dims {
        emb: super::EMB,
        hid: super::model::HID,
        cards: 0,
        opts: 0,
    };

    /// Refuses a width that is not a multiple of 4 in its range, and a row
    /// count that is neither 0 nor a power of two up to [`MAX_ROWS`].
    pub fn check(&self) -> Result<(), &'static str> {
        let wide = |w: usize, most: usize| w.is_multiple_of(4) && (4..=most).contains(&w);
        if !wide(self.emb, MAX_EMB) {
            return Err("an embedding width that is not a multiple of 4 in 4..=128");
        }
        if !wide(self.hid, MAX_HID) {
            return Err("a hidden width that is not a multiple of 4 in 4..=512");
        }
        let rows = |n: usize| n == 0 || (n.is_power_of_two() && n <= MAX_ROWS);
        if !rows(self.cards) || !rows(self.opts) {
            return Err("table rows that are not 0 or a power of two up to 2^20");
        }
        Ok(())
    }

    /// Whether the net reads card keys.
    pub const fn keyed(&self) -> bool {
        self.cards + self.opts > 0
    }

    /// The encoder the net reads: `rows/4` for its keys, else `rows/2`.
    pub const fn schema(&self) -> &'static Schema {
        if self.keyed() { &ROWS_4 } else { &ROWS_2 }
    }

    /// The front end's version.
    pub const fn front(&self) -> u32 {
        if self.keyed() { FRONT_KEYED } else { FRONT }
    }

    /// A seat row's own pools' end, where the game's features start.
    pub const fn game_at(&self) -> usize {
        OWN + PLACES * self.emb
    }

    /// Where a seat row's input holds the board pools.
    pub const fn board(&self) -> usize {
        self.game_at() + front::GAME.len()
    }

    /// A seat row's input.
    pub const fn seat_in(&self) -> usize {
        self.board() + PLACES * self.emb
    }

    /// The trunk's input.
    pub const fn trunk_in(&self) -> usize {
        2 * self.hid
    }

    /// An option row's input.
    pub const fn opt_in(&self) -> usize {
        front::OPTION.len() + 3 * self.emb + 2 * self.hid
    }

    /// The six dense layers' (`k`, `n`), in file order.
    pub const fn dense(&self) -> [(usize, usize); 6] {
        [
            (OBJ, self.emb),
            (self.seat_in(), self.hid),
            (self.trunk_in(), self.hid),
            (self.hid, 1),
            (self.opt_in(), self.hid),
            (self.hid, 1),
        ]
    }

    /// The two tables' (rows, width): the objects', the options'.
    pub const fn tables(&self) -> [(usize, usize); 2] {
        [(self.cards, self.emb), (self.opts, self.hid)]
    }

    /// Parameters in all.
    pub fn params(&self) -> usize {
        let d: usize = self.dense().iter().map(|&(k, n)| n * (k + 1)).sum();
        d + self.tables().iter().map(|&(r, w)| r * w).sum::<usize>()
    }
}

const _: () = assert!(Dims::V1.seat_in() == super::SEAT_IN && Dims::V1.game_at() == GAME_AT);

/// The row of `rows` (0 or a power of two) a card of key `key` has; none for
/// key 0.
pub fn card_row(key: i32, rows: usize) -> Option<usize> {
    (key > 0 && rows > 0).then(|| key as usize & (rows - 1))
}

/// The row of `rows` an option has that names a card of key `key`.
pub fn option_row(key: i32, (class, ability, face, mode): Verb, rows: usize) -> Option<usize> {
    (key > 0 && rows > 0).then(|| {
        let verb = u32::from_le_bytes([class, ability, face, mode]);
        let mut h = (key as u64) << 32 | u64::from(verb);
        h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (h ^ (h >> 31)) as usize & (rows - 1)
    })
}

/// What an option does to the card it names: its class, ability, face and
/// mode.
pub type Verb = (u8, u8, u8, u8);

/// Object row `i`'s card key in a `rows/4` observation.
pub fn object_key(at: &At, x: &Obs<'_>, i: usize) -> i32 {
    at.object(x, i).get(2).copied().unwrap_or(0)
}

/// The key of the card option row `j` of a `rows/4` observation of `n`
/// objects names (the object that is its subject, else a library card), and
/// what it does to it.
pub fn option_key(at: &At, x: &Obs<'_>, j: usize, n: usize) -> (i32, Verb) {
    let r = front::option_cells(x, j);
    let c = |i: usize| r.get(i).copied().unwrap_or(0);
    let key = match c(1) {
        gx_encode::rows::OBJECT => {
            front::obj_ref(Some(c(2)), n).map_or(0, |i| object_key(at, x, i))
        }
        LIBRARY_CARD => c(2),
        _ => 0,
    };
    (key, (c(0) as u8, c(5) as u8, c(6) as u8, c(7) as u8))
}

/// A card table: `rows` rows of `width` weights and their one multiplier.
#[derive(Clone, Debug, Default)]
pub struct Table {
    width: usize,
    w: Vec<i8>,
    mult: i32,
}

impl Table {
    /// The largest multiplier.
    pub const MAX_MULT: i32 = 32_767;
    /// The most a row can add to a sum: what a layer fed by a table keeps
    /// free under the `i32` bound.
    pub const HEADROOM: i64 = 128 * Table::MAX_MULT as i64;

    /// A table's bytes in a net file: its weights row by row, then the
    /// multiplier (`i32`, little-endian).
    pub fn bytes(w: &[i8], mult: i32) -> Vec<u8> {
        let mut b: Vec<u8> = w.iter().map(|&v| v as u8).collect();
        b.extend_from_slice(&mult.to_le_bytes());
        b
    }

    /// Reads a table of `rows` rows of `width` ([`Table::bytes`]).
    pub fn read(b: &[u8], rows: usize, width: usize) -> Result<Table, &'static str> {
        let Some((w, mult)) = b.split_last_chunk::<4>() else {
            return Err("a table cut short");
        };
        let mult = i32::from_le_bytes(*mult);
        if w.len() != rows * width {
            return Err("a table's length is not its shape's");
        }
        if !(1..=Table::MAX_MULT).contains(&mult) {
            return Err("a table multiplier outside 1..=32767");
        }
        Ok(Table {
            width,
            w: w.iter().map(|&v| v as i8).collect(),
            mult,
        })
    }

    /// Builds a table directly from `w` (`rows * width` weights) and `mult`.
    pub fn from_parts(
        w: Vec<i8>,
        rows: usize,
        width: usize,
        mult: i32,
    ) -> Result<Table, &'static str> {
        if w.len() != rows * width {
            return Err("a table's length is not its shape's");
        }
        if !(1..=Table::MAX_MULT).contains(&mult) {
            return Err("a table multiplier outside 1..=32767");
        }
        Ok(Table { width, w, mult })
    }

    /// Updates table weights and multiplier in place, reusing the backing
    /// buffer.
    pub fn update(
        &mut self,
        w: &[i8],
        rows: usize,
        width: usize,
        mult: i32,
    ) -> Result<(), &'static str> {
        if w.len() != rows * width {
            return Err("a table's length is not its shape's");
        }
        if !(1..=Table::MAX_MULT).contains(&mult) {
            return Err("a table multiplier outside 1..=32767");
        }
        self.width = width;
        self.w.resize(w.len(), 0);
        self.w.copy_from_slice(w);
        self.mult = mult;
        Ok(())
    }

    /// Its multiplier.
    pub fn mult(&self) -> i32 {
        self.mult
    }

    /// Its rows.
    pub fn rows(&self) -> usize {
        self.w.len().checked_div(self.width).unwrap_or(0)
    }

    /// Adds row `row` (when there is one) to a layer's sums `acc`.
    #[inline]
    pub fn add(&self, l: Level, row: Option<usize>, acc: &mut [i32]) -> Result<(), ShapeError> {
        match row.and_then(|r| self.w.get(r * self.width..(r + 1) * self.width)) {
            Some(w) => add_row(l, w, self.mult, acc),
            None => Ok(()),
        }
    }

    /// Refuses biases that, with a row added, could take a sum of `k` inputs
    /// out of `i32`.
    pub(crate) fn fits(&self, k: usize, bias: &[i32]) -> Result<(), &'static str> {
        let free = i64::from(i32::MAX) - MAX_PRODUCT * k as i64 - Table::HEADROOM;
        if self.rows() > 0 && bias.iter().any(|&b| i64::from(b).abs() > free) {
            return Err("a bias past the i32 bound under a table");
        }
        Ok(())
    }
}
