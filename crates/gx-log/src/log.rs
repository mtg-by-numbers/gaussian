//! `gx-log::log`: event logs.
//!
//! Design: [03-events-journal.md](../../../docs/hld/03-events-journal.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! The `Full` journal ([`FullRing`]): every event row `emit` records under the
//! `Full` mode, in log order, and the 64-bit chain hash folded over them
//! ([`step`], defined in the crate doc as `gxchain64` version 1). Rows live in
//! pages of [`ROWS_PER_PAGE`] 16-byte rows, 64 KB each, taken from a
//! `gx_alloc` node slab built with the signed-off scope `log.ring`, so the ring
//! allocates only inside `alloc_scope!(log.ring)`: one page per 4,096 rows,
//! never per row (03 "Cost and allocation", 14 "Cost and allocation").
//!
//! A `Full` journal mark ([`FullMark`], 16 bytes) holds the ring tail and the
//! chain hash; [`FullRing::restore`] truncates the ring to the tail and puts the
//! hash back, so no event after the mark survives a rollback (03 "Undo marks").
//! Pages past the tail are kept and overwritten by later appends, so a
//! rollback and replay of the same events allocates nothing.

use gx_alloc::check::{self, ScopeId};
use gx_alloc::pool::{NODES_PER_CHUNK, NodeSlab, Ring};
use gx_state::event::Event;
use gx_state::journal::FullMark;

/// Bytes of one event row (03 "Data").
pub const ROW_BYTES: usize = 16;
/// Rows in one page: one node-slab chunk.
pub const ROWS_PER_PAGE: usize = NODES_PER_CHUNK;
/// Bytes in one page: 64 KB (03 "Cost and allocation").
pub const PAGE_BYTES: usize = ROWS_PER_PAGE * ROW_BYTES;
const _: () = assert!(PAGE_BYTES == 64 * 1024);

/// The signed-off scope every ring allocation sits in (`alloc/signoffs.toml`).
pub const SCOPE: ScopeId = check::lookup("log.ring");

/// One event row as the ring stores and the hash reads it.
pub type Row = [u8; ROW_BYTES];

/// The chain hash of an empty log (`gxchain64` v1 `SEED`).
pub const SEED: u64 = 0x6A09_E667_F3BC_C908;
/// `gxchain64` v1 word multiplier.
pub const M1: u64 = 0x9E37_79B9_7F4A_7C15;
/// `gxchain64` v1 state multiplier.
pub const M2: u64 = 0xD6E8_FEB8_6659_FD93;

/// Folds one 16-byte row into the running chain hash `h` (`gxchain64` v1;
/// the full definition and golden vectors are in the crate doc).
pub const fn step(h: u64, row: &Row) -> u64 {
    let w0 = u64::from_le_bytes([
        row[0], row[1], row[2], row[3], row[4], row[5], row[6], row[7],
    ]);
    let w1 = u64::from_le_bytes([
        row[8], row[9], row[10], row[11], row[12], row[13], row[14], row[15],
    ]);
    let h = (h ^ w0.wrapping_mul(M1)).rotate_left(29).wrapping_mul(M2);
    let h = (h ^ w1.wrapping_mul(M1)).rotate_left(29).wrapping_mul(M2);
    h ^ (h >> 32)
}

/// The chain hash of `rows`, folded from [`SEED`] in order.
pub fn chain<'a>(rows: impl IntoIterator<Item = &'a Row>) -> u64 {
    rows.into_iter().fold(SEED, step)
}

/// The `Full` journal: event rows in 64 KB pages and their chain hash.
pub struct FullRing {
    pages: NodeSlab<Row>,
    tail: u32,
    hash: u64,
}

impl Default for FullRing {
    fn default() -> Self {
        Self::new()
    }
}

impl FullRing {
    /// An empty ring with the [`SEED`] hash; allocates nothing until the first append.
    pub fn new() -> Self {
        Self {
            pages: NodeSlab::new(SCOPE),
            tail: 0,
            hash: SEED,
        }
    }

    /// Appends one event and folds it into the chain hash. Allocates a page
    /// (inside `log.ring`) only when the tail crosses into a page never used.
    pub fn append(&mut self, ev: &Event) {
        self.append_row(&ev.to_bytes());
    }

    /// Appends one row as [`FullRing::append`] does.
    pub fn append_row(&mut self, row: &Row) {
        let at = self.tail;
        if at < self.pages.len() {
            *self.pages.get_mut(gx_alloc::pool::NodeId(at)) = *row;
        } else {
            self.pages.push(*row);
        }
        self.tail = at.checked_add(1).expect("gx-log: Full ring over u32 rows");
        self.hash = step(self.hash, row);
    }

    /// The `Full` journal mark: the ring tail and the chain hash now.
    pub fn mark(&self) -> FullMark {
        FullMark {
            ring_tail: self.tail,
            reserve: 0,
            chain_hash: self.hash,
        }
    }

    /// Rolls back to `mark`: truncates the ring to its tail and restores its
    /// chain hash. A mark past the tail was never taken from this ring (it
    /// cannot exist after an earlier restore below it) and panics.
    pub fn restore(&mut self, mark: FullMark) {
        assert!(
            mark.ring_tail <= self.tail,
            "gx-log: Full journal mark past the ring tail"
        );
        self.tail = mark.ring_tail;
        self.hash = mark.chain_hash;
    }

    /// Rows in the log.
    pub fn len(&self) -> u32 {
        self.tail
    }

    /// True with no rows.
    pub fn is_empty(&self) -> bool {
        self.tail == 0
    }

    /// The chain hash over every row in the log.
    pub fn hash(&self) -> u64 {
        self.hash
    }

    /// Row `i`, if logged.
    pub fn row(&self, i: u32) -> Option<&Row> {
        (i < self.tail).then(|| self.pages.get(gx_alloc::pool::NodeId(i)))
    }

    /// Event `i`, if logged.
    pub fn event(&self, i: u32) -> Option<Event> {
        self.row(i).map(Event::from_bytes)
    }

    /// The rows in log order.
    pub fn rows(&self) -> impl Iterator<Item = &Row> + '_ {
        (0..self.tail).map(|i| self.pages.get(gx_alloc::pool::NodeId(i)))
    }

    /// Pages allocated so far, in use or kept past the tail.
    pub fn pages(&self) -> usize {
        (self.pages.len() as usize).div_ceil(ROWS_PER_PAGE)
    }

    /// Bytes in the ring's arena.
    pub fn arena_bytes(&self) -> u64 {
        self.pages.arena_bytes()
    }

    /// Copies rows `from..` into an export ring (14 "Log export ring"),
    /// blocking while it is full; returns the new export cursor. Allocates
    /// nothing: the export ring was allocated when it was built.
    pub fn export(&self, from: u32, out: &Ring<Row>) -> u32 {
        for i in from..self.tail {
            out.push(*self.pages.get(gx_alloc::pool::NodeId(i)));
        }
        self.tail.max(from)
    }
}

/// `emit` under the `Full` journal mode appends through this (03 "Undo marks").
impl gx_state::journal::FullLog for FullRing {
    fn append(&mut self, ev: &Event) {
        FullRing::append(self, ev)
    }
    fn mark(&self) -> FullMark {
        FullRing::mark(self)
    }
    fn restore(&mut self, mark: FullMark) {
        FullRing::restore(self, mark)
    }
}
