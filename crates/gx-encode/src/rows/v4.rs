//! `gx-encode::rows::v4`: the encoder `rows/4`, `rows/2` with stable card keys.
//!
//! Design: [22-encoders.md](../../../../docs/hld/22-encoders.md) ("The
//! reference encoder"); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! `rows/2` names a card by its number in the linked program. Those numbers
//! are dense over one game's decks, so one card has another number in
//! another pairing and a net cannot learn anything from them. `rows/4` has
//! `rows/2`'s blocks, widths and bounds, and writes the card's key
//! ([`crate::facts::card_key`]) in the two places `rows/2` writes the number:
//!
//! - `objects` column [`CARD`], `card_key` here;
//! - an option whose subject is a library card the seat sees
//!   ([`LIBRARY_CARD`]): the subject value is the key alone, so two copies
//!   of one card are equal rows.
//!
//! **The fence is the view's.** A key is looked up from the number `rows/2`
//! wrote, which is 0 for every object the seat does not know, so `rows/4`
//! tells a seat nothing `rows/2` does not. 0 stays "not known, or no card": a
//! token has no key.
//!
//! The keys come with the card facts the driver attaches to the view
//! ([`SeatView::with_facts`]). Without them every key is 0; a driver that
//! runs a net over `rows/4` checks [`crate::facts::CardFacts::has_keys`].
//!
//! Every other cell equals `rows/2`'s, so a net that reads no card number
//! reads the same features from either encoder.

use super::v2::{BLOCKS as BLOCKS_2, OBJECT2_COLS, OBJECT2_W, OPTION2_W, ROWS_2, Rows2};
use crate::encoder::{EncodeError, Out, SeatEncoder};
use crate::facts::CardFacts;
use crate::schema::{Block, Col, Elem, Schema};
use crate::view::{Pending, SeatView};

/// The `objects` column of the card.
const CARD: usize = 2;
/// An option row's subject kind, and the subject after it.
const SUBJECT_KIND: usize = 1;
/// The `subject_kind` cell value for a library card the seat sees: the
/// subject value names the card (`rows/1`, `rows/2`: its program number and,
/// from bit 16, its place among the known copies; `rows/4`: its key).
pub const LIBRARY_CARD: i32 = 4;

const OBJECT4_COLS: [Col; OBJECT2_COLS.len()] = {
    let mut c = OBJECT2_COLS;
    c[CARD] = Col::new("card_key", Elem::Id);
    c
};

const BLOCKS: [Block; 4] = {
    let mut b = BLOCKS_2;
    b[2].cols = &OBJECT4_COLS;
    b
};

/// `rows/4`'s schema.
pub const ROWS_4: Schema = Schema {
    name: "rows/4",
    version: 1,
    blocks: &BLOCKS,
    options: ROWS_2.options,
    hidden: false,
};

/// `rows/2` with stable card keys.
#[derive(Clone, Copy, Debug, Default)]
pub struct Rows4;

/// Card number `card` (a cell) to its key.
fn key(facts: Option<&CardFacts>, card: i32) -> i32 {
    let id = u16::try_from(card).unwrap_or(0);
    facts.map_or(0, |f| f.key(id))
}

/// Turns the state cells `rows/2` wrote (`objects` counted rows) into
/// `rows/4`'s: each card number to its key.
pub fn key_state(cells: &mut [i32], objects: usize, facts: Option<&CardFacts>) {
    let rows = cells.get_mut(ROWS_2.offset(2)..).unwrap_or(&mut []);
    for row in rows.chunks_exact_mut(usize::from(OBJECT2_W)).take(objects) {
        row[CARD] = key(facts, row[CARD]);
    }
}

/// Turns the `n` option rows `rows/2` wrote into `rows/4`'s.
pub fn key_options(options: &mut [i32], n: usize, facts: Option<&CardFacts>) {
    for row in options.chunks_exact_mut(usize::from(OPTION2_W)).take(n) {
        if row[SUBJECT_KIND] == LIBRARY_CARD {
            row[SUBJECT_KIND + 1] = key(facts, row[SUBJECT_KIND + 1] & 0xffff);
        }
    }
}

impl SeatEncoder for Rows4 {
    fn schema(&self) -> &Schema {
        &ROWS_4
    }

    fn encode(&self, v: &SeatView<'_>, out: &mut Out<'_>) -> Result<(), EncodeError> {
        Rows2.encode(v, out)?;
        key_state(out.cells, v.object_count(), v.facts());
        Ok(())
    }

    fn encode_options(
        &self,
        v: &SeatView<'_>,
        p: &Pending<'_>,
        out: &mut [i32],
    ) -> Result<usize, EncodeError> {
        let n = Rows2.encode_options(v, p, out)?;
        key_options(out, n, v.facts().or(p.facts));
        Ok(n)
    }
}
