//! `gx-log::log`: event logs.
//!
//! Design: [03-events-journal.md](../../../docs/hld/03-events-journal.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! The `Full` journal ([`FullRing`]): every event row `emit` records under the
//! `Full` mode, in log order, and the 64-bit chain hash folded over them
//! ([`step`], defined in the crate doc as `gxchain64` version 1). It is a true
//! ring of [`RING_ROWS`] 16-byte rows (14 "`Full` journal ring"), allocated
//! once inside `alloc_scope!(log.ring)` when the ring is built, so appending,
//! marking and rollback allocate nothing. The tail is a monotonic u64; row `i`
//! lives in slot `i mod N`. When the ring is full an append overwrites the
//! oldest row: there is no capacity stall, and the chain hash keeps folding
//! across wraps, so it always covers every row since the game began.
//!
//! A `Full` journal mark ([`FullMark`], 16 bytes) holds the tail and the chain
//! hash; [`FullRing::restore`] truncates the ring to the tail and puts the hash
//! back. A mark whose rows the ring has wrapped over (older than N rows) is
//! refused with [`FullLogError::Overwritten`], so rollback is exact or refused.
//! Replay from game start reads the export ring or a state-blob checkpoint plus
//! the rows after it (12, 14); the ring itself replays only while no row has
//! been overwritten ([`FullRing::oldest`] is 0).

use gx_alloc::check::{self, ScopeId};
use gx_alloc::pool::Ring;
use gx_state::event::Event;
use gx_state::journal::{FullLogError, FullMark};

/// Bytes of one event row (03 "Data").
pub const ROW_BYTES: usize = 16;
/// Rows in the ring, N (14 "`Full` journal ring"): a power of two at least
/// the most events one open mark can hold (2,792: the mark buffer's 44,664
/// record bytes over 16, its smallest record) and a window of four busy
/// four-seat rounds of 8,192 events each.
pub const RING_ROWS: usize = 32_768;
/// Bytes the ring allocates once, when it is built: 16 x N = 512 KiB.
pub const RING_BYTES: usize = RING_ROWS * ROW_BYTES;
const _: () = assert!(RING_ROWS.is_power_of_two() && RING_BYTES == 512 * 1024);
const MASK: u64 = RING_ROWS as u64 - 1;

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
#[inline]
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

/// The `Full` journal: a ring of [`RING_ROWS`] event rows and their chain hash.
pub struct FullRing {
    rows: Box<[Row]>,
    tail: u64,
    hash: u64,
    /// The oldest row the ring holds: the highest `tail - N` ever seen. A
    /// restore never lowers it, so the slots the rolled-back rows overwrote
    /// never read as history.
    floor: u64,
}

impl Default for FullRing {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for FullRing {
    fn drop(&mut self) {
        gx_alloc::alloc_scope!(log.ring);
        drop(core::mem::take(&mut self.rows));
    }
}

/// Export rows the ring no longer holds: the exporter fell more than N rows
/// behind (14 "Log export ring").
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Overwritten {
    /// The first row asked for.
    pub from: u64,
    /// The oldest row the ring still holds.
    pub oldest: u64,
}

/// Why an export was refused.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExportError {
    /// The rows were overwritten: the exporter fell more than N rows behind.
    Overwritten(Overwritten),
    /// `from` is past the tail: rows that were rolled back, or never
    /// appended.
    Ahead {
        /// The first row asked for.
        from: u64,
        /// The ring's tail.
        tail: u64,
    },
}

impl FullRing {
    /// An empty ring with the [`SEED`] hash: its one allocation, 16 x N bytes
    /// inside `log.ring`, is made here and never again.
    pub fn new() -> Self {
        let rows = {
            gx_alloc::alloc_scope!(log.ring);
            vec![[0u8; ROW_BYTES]; RING_ROWS].into_boxed_slice()
        };
        Self {
            rows,
            tail: 0,
            hash: SEED,
            floor: 0,
        }
    }

    /// An empty ring that continues a log at `tail` with chain hash `hash` (a
    /// record's checkpoint, #439): `len()` is `tail`, so the next row is row
    /// `tail`, and `oldest()` is `tail` too, so a mark taken before it is
    /// refused by `check` and `restore` as a wrapped one is. Its one
    /// allocation is [`FullRing::new`]'s.
    pub fn resume(hash: u64, tail: u64) -> Self {
        let mut r = Self::new();
        r.tail = tail;
        r.hash = hash;
        r.floor = tail;
        r
    }

    /// Appends one event and folds it into the chain hash; allocates nothing.
    #[inline]
    pub fn append(&mut self, ev: &Event) {
        self.append_row(&ev.to_bytes());
    }

    /// Appends one row as [`FullRing::append`] does. A full ring overwrites
    /// its oldest row; there is no capacity stall.
    #[inline]
    pub fn append_row(&mut self, row: &Row) {
        self.rows[(self.tail & MASK) as usize] = *row;
        self.tail += 1;
        self.floor = self.floor.max(self.tail.saturating_sub(RING_ROWS as u64));
        self.hash = step(self.hash, row);
    }

    /// The `Full` journal mark: the tail and the chain hash now.
    pub fn mark(&self) -> FullMark {
        FullMark {
            ring_tail: self.tail,
            chain_hash: self.hash,
        }
    }

    /// Whether a rollback to `mark` can run: its tail is not past the ring's,
    /// and no row after it has been overwritten. Changes nothing.
    pub fn check(&self, mark: FullMark) -> Result<(), FullLogError> {
        if mark.ring_tail > self.tail {
            return Err(FullLogError::Ahead {
                mark: mark.ring_tail,
                tail: self.tail,
            });
        }
        if mark.ring_tail < self.oldest() {
            return Err(FullLogError::Overwritten {
                mark: mark.ring_tail,
                oldest: self.oldest(),
            });
        }
        Ok(())
    }

    /// Rolls back to `mark`: truncates the ring to its tail and restores its
    /// chain hash. A mark older than N rows, or past the tail, is refused and
    /// changes nothing. `oldest` stays where it was.
    pub fn restore(&mut self, mark: FullMark) -> Result<(), FullLogError> {
        self.check(mark)?;
        self.tail = mark.ring_tail;
        self.hash = mark.chain_hash;
        Ok(())
    }

    /// Rows appended since the game began (the monotonic tail).
    pub fn len(&self) -> u64 {
        self.tail
    }

    /// True with no rows held: a ring resumed at a checkpoint holds none
    /// until the next append, though its tail is past 0 (#1640).
    pub fn is_empty(&self) -> bool {
        self.tail == self.floor
    }

    /// The oldest row the ring still holds: 0 until the first wrap. It only
    /// goes up, a restore included; `check` keeps every mark at or above it,
    /// so `oldest() <= len()` always holds.
    pub fn oldest(&self) -> u64 {
        self.floor
    }

    /// The chain hash over every row since the game began, wraps included.
    pub fn hash(&self) -> u64 {
        self.hash
    }

    /// Row `i`, if the ring still holds it.
    pub fn row(&self, i: u64) -> Option<&Row> {
        (i >= self.oldest() && i < self.tail).then(|| &self.rows[(i & MASK) as usize])
    }

    /// Event `i`, if the ring still holds it.
    pub fn event(&self, i: u64) -> Option<Event> {
        self.row(i).map(Event::from_bytes)
    }

    /// The rows the ring holds, oldest first.
    pub fn rows(&self) -> impl Iterator<Item = &Row> + '_ {
        (self.oldest()..self.tail).map(|i| &self.rows[(i & MASK) as usize])
    }

    /// Bytes the ring holds: 16 x N, fixed.
    pub fn ring_bytes(&self) -> usize {
        self.rows.len() * ROW_BYTES
    }

    /// Copies rows `from..` into an export ring (14 "Log export ring"),
    /// blocking while it is full; returns the new export cursor. Allocates
    /// nothing. Rows the ring has wrapped over are refused: the exporter must
    /// stay within N rows of the tail.
    pub fn export(&self, from: u64, out: &Ring<Row>) -> Result<u64, ExportError> {
        if from < self.oldest() {
            return Err(ExportError::Overwritten(Overwritten {
                from,
                oldest: self.oldest(),
            }));
        }
        if from > self.tail {
            return Err(ExportError::Ahead {
                from,
                tail: self.tail,
            });
        }
        for i in from..self.tail {
            out.push(self.rows[(i & MASK) as usize]);
        }
        Ok(self.tail)
    }
}

/// `emit` under the `Full` journal mode appends through this (03 "Undo marks").
impl gx_state::journal::FullLog for FullRing {
    #[inline]
    fn append(&mut self, ev: &Event) {
        FullRing::append(self, ev)
    }
    fn mark(&self) -> FullMark {
        FullRing::mark(self)
    }
    fn check(&self, mark: FullMark) -> Result<(), FullLogError> {
        FullRing::check(self, mark)
    }
    fn restore(&mut self, mark: FullMark) -> Result<(), FullLogError> {
        FullRing::restore(self, mark)
    }
}
