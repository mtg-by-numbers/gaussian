//! `gx-state::journal`: NoJournal, Undo, Full; the undo mark and mark buffer.
//!
//! Design: [03-events-journal.md](../../../docs/hld/03-events-journal.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! The journal modes are types ([`NoJournal`], [`Undo`], [`Full`]) behind the
//! [`Journal`] trait, so the mode is a type parameter (03 "Decisions"). The
//! [`MarkBuffer`] is the store region of D6: a fixed record stack of
//! [`UndoRec`] headers, each followed by the prior bytes it saved (or, for a
//! `keep` record, 16-byte events rollback re-emits, CR 734.1), plus a stack of
//! four undo marks ([`Mark`]). It never allocates and never panics on
//! overflow: it returns [`CapacityExceeded`].
//!
//! Byte layout of `MarkBuffer<LEN>` (`#[repr(C)]`, no padding, all-zero is the
//! empty buffer): `LEN` bytes whose first [`CURSOR_BYTES`] are the cursor
//! (`head: u32` little-endian, the record bytes in use; `open: u8`, marks
//! open; `save_used: u16`, the open savepoint's frame line, zero with none;
//! `bare: u8`, 1 while a bare savepoint is open, keeping records with no
//! mark, [`MarkBuffer::bare`]), the records after it; then four 24-byte marks.
//! A savepoint ([`MarkBuffer::savepoint`]) is open only inside one event
//! batch, never across a decision, so `save_used` is zero at every decision.
//! The cursor and `Mark::buffer_at` are u32 because the eight-seat buffer
//! passes 64 KB (01 "Bookkeeping worst cases").
//! Bytes past `head` and marks past `open` are always zero, so a rollback
//! gives a buffer byte-equal to the one at the mark.

use crate::event::Event;

mod marks;
mod ops;
mod rollback;
use rollback::SEG;
mod savepoint;
mod wire;
pub use ops::MarkOps;
pub use savepoint::Savepoint;
pub use wire::WireError;

pub use crate::store::d03_events_journal::{FullMark, Mark, UndoRec};

/// The four-seat mark buffer's bytes (01 "Byte ledger", "Bookkeeping worst
/// cases"): the cursor plus 45,496 record bytes, which hold the largest stated
/// four-seat transition under one `Undo` mark (each seat shuffles a 10-card
/// hand and a 50-card graveyard into its library and draws seven, with the
/// spell, the control stack below the mark and four `Full` marks: 45,456 B),
/// rounded to a whole 64-byte line. Then four 24-byte marks. The eight-seat
/// store sizes its own from the same case (`store::n8::MARK_BYTES`).
pub const MARK_BUFFER_BYTES: usize = 45_504;
/// Open undo marks at most (03 "Data": the mark stack is four deep).
pub const MAX_MARKS: usize = 4;
/// Bytes at the start of the buffer that hold its cursor.
pub const CURSOR_BYTES: usize = 8;
/// Cursor byte that holds the open-mark count, after the u32 head.
const OPEN_AT: usize = 4;
/// Cursor bytes that hold the open savepoint's frame line (u16), after the count.
const SAVE_USED_AT: usize = 5;
/// Cursor byte that is 1 while a bare savepoint is open (03 "Savepoints").
const BARE_AT: usize = 7;
/// Prior bytes one record holds at most (`UndoRec::len` is a `u8`).
pub const MAX_PRIOR: usize = 255;
/// Bytes of one keep record: one event row.
pub const KEEP_BYTES: usize = 16;

mod ids;
pub use ids::{pool, region};

mod push;

// ---------------------------------------------------------------- full log

/// Why a `Full` log cannot roll back to a [`FullMark`] (03 "Undo marks"; 14
/// "`Full` journal ring").
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FullLogError {
    /// The ring has wrapped over rows after the mark: the mark is older than
    /// the ring's N rows, so rolling back to it cannot be exact.
    Overwritten {
        /// The mark's tail.
        mark: u64,
        /// The oldest row the ring still holds.
        oldest: u64,
    },
    /// The mark's tail is past the ring's tail: it was never taken from this
    /// ring, or an earlier rollback went below it.
    Ahead {
        /// The mark's tail.
        mark: u64,
        /// The ring's tail.
        tail: u64,
    },
}

/// The `Full` journal's event log, implemented in `gx-log` (gx-state cannot
/// depend on it, D3). `()` is the no-op log `NoJournal` and `Undo` pass.
/// Dyn-compatible (#488): `L: FullLog + ?Sized` bounds take a `dyn FullLog`.
///
/// A log that replays a game is also a [`StagedLog`] and says so through
/// [`FullLog::staged`] (03 "Invariants and verify").
pub trait FullLog {
    /// This log's staged-payload side, if it takes staged payloads. `None`
    /// (the default): `emit` computes none and stages nothing; the default
    /// inlines to a constant, so a log that only counts or hashes rows pays
    /// nothing for the seam.
    #[inline]
    fn staged(&mut self) -> Option<&mut dyn StagedLog> {
        None
    }
    /// Append one event row to the ring and fold it into the chain hash.
    fn append(&mut self, ev: &Event);
    /// The ring tail and chain hash, saved beside an open undo mark (03, `Full` journal mark).
    fn mark(&self) -> FullMark;
    /// Check that a rollback to `mark` can run, changing nothing (rollback
    /// asks before it restores any store byte).
    fn check(&self, mark: FullMark) -> Result<(), FullLogError>;
    /// Truncate to a saved mark and restore its hash (rollback, D6); a mark
    /// the ring has wrapped past, or one ahead of its tail, is refused.
    fn restore(&mut self, mark: FullMark) -> Result<(), FullLogError>;
}

/// A `Full` log that takes each row's staged payload (#371, #488): what a
/// record fed by the game alone needs to replay. The words live in the
/// caller's `Scratch` or on `emit`'s stack and are valid only for the call:
/// a log that keeps them copies them into storage its own edge allocated, so
/// the core never allocates for it (14).
pub trait StagedLog: FullLog {
    /// The staged payload of the row the next [`FullLog::append`] takes,
    /// called just before it and only for a row that has one: a `FramePush`
    /// body; a `CeAdd` record and, when its scope names a locked set, the
    /// set's words; a `TriggerPend` record and its LKI images; a
    /// `DelayedAdd` record; a `Shuffle`'s order, whatever its source (an
    /// `Rng` order is the one the fold drew). Exactly the words the fold
    /// read. A `Chance` result needs none: its row carries it.
    fn stage(&mut self, ev: &Event, words: &[u16]);
}

impl FullLog for () {
    fn append(&mut self, _ev: &Event) {}
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _mark: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _mark: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

/// Bytes of a [`region::FULL`] record's body.
pub const FULL_BYTES: usize = 16;

const fn full_to_bytes(m: &FullMark) -> [u8; FULL_BYTES] {
    let t = m.ring_tail.to_le_bytes();
    let h = m.chain_hash.to_le_bytes();
    [
        t[0], t[1], t[2], t[3], t[4], t[5], t[6], t[7], h[0], h[1], h[2], h[3], h[4], h[5], h[6],
        h[7],
    ]
}

const fn full_from_bytes(b: &[u8]) -> FullMark {
    let Some((t, rest)) = b.split_first_chunk::<8>() else {
        return FullMark::ZERO;
    };
    let Some((h, _)) = rest.split_first_chunk::<8>() else {
        return FullMark::ZERO;
    };
    FullMark {
        ring_tail: u64::from_le_bytes(*t),
        chain_hash: u64::from_le_bytes(*h),
    }
}

// ---------------------------------------------------------------- modes

/// A journal mode (03 "Undo marks", the mode table).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Keeps nothing beyond the open mark.
    NoJournal,
    /// Also keeps marks the caller opens (search undoes a transition in place).
    Undo,
    /// Also keeps every event in `gx-log`'s ring, with its chain hash.
    Full,
}

/// The journal type parameter: `emit<J: Journal>` (03 "Algorithms").
pub trait Journal {
    /// The mode.
    const MODE: Mode;
    /// Whether callers other than the Cast and Activate frames may open marks.
    const CALLER_MARKS: bool;
    /// Whether every event is appended to the `Full` ring (frame events included, D17).
    const RECORDS_EVENTS: bool;
}

/// Only the open mark's records; one branch per event with no mark open.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct NoJournal;
/// Marks the caller opens too, for undo in search.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Undo;
/// Every event recorded in the `Full` ring (in `gx-log`), plus a [`FullMark`] per open mark.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Full;

impl Journal for NoJournal {
    const MODE: Mode = Mode::NoJournal;
    const CALLER_MARKS: bool = false;
    const RECORDS_EVENTS: bool = false;
}
impl Journal for Undo {
    const MODE: Mode = Mode::Undo;
    const CALLER_MARKS: bool = true;
    const RECORDS_EVENTS: bool = false;
}
impl Journal for Full {
    const MODE: Mode = Mode::Full;
    const CALLER_MARKS: bool = true;
    const RECORDS_EVENTS: bool = true;
}

// ---------------------------------------------------------------- errors

/// Which capacity ran out.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Capacity {
    /// The mark buffer's record bytes (`CapacityExceeded{undo}`, D6).
    Undo,
    /// The four-deep mark stack.
    Marks,
    /// One record's prior bytes or keep events (at most 255).
    Record,
    /// The caller's keep output is shorter than the keep records to re-emit.
    KeepOut,
    /// The counter spill pool (01, "counter cell": a fourth kind past the inline cells).
    Counters,
    /// The control stack's `6 x S` frame bytes, or its depth (04, D7).
    Frames,
    /// The turn plan's eight inserted steps or eight queued extra turns (04, CR 500.7 to 500.10).
    TurnPlan,
    /// Every slot is live: a new object (a token, a copy, an ability on the
    /// stack) has no free slot (01 "Failure modes": more than S objects).
    Slots,
    /// A mana pool's 12 unit cells or a cell's u16 count (05 "Data",
    /// CR 106.6), or the targets pool (05).
    Pool,
    /// A slot's u16 incarnation would wrap, so an old ObjRef would resolve again (01 "Failure modes", CR 400.7).
    Incarnation,
    /// A derived view's pool ran out (06 "Cost and allocation"); `need` is
    /// the view's id.
    View,
    /// The patch pool ran out or a patch's `refs` count reached 255 (11 "Patch lifetime").
    Patch,
    /// The pile pool ran out (11 "Failure modes", CR 713, 731).
    Pile,
    /// A transition's staged rows (`Scratch`'s event batch or the
    /// replacement staging) are full (03 "Event batches", 07).
    Staging,
}

/// A capacity stall: counted and shown to the gate, never a fork (D6).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CapacityExceeded {
    /// What ran out.
    pub what: Capacity,
    /// Units needed (bytes, marks, or events).
    pub need: u32,
    /// Units free.
    pub free: u32,
}

impl CapacityExceeded {
    /// One record's prior bytes are over [`MAX_PRIOR`] (03 "Undo marks").
    pub const fn record(need: usize) -> Self {
        Self {
            what: Capacity::Record,
            need: need as u32,
            free: MAX_PRIOR as u32,
        }
    }
}

/// A rollback or close that cannot run.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MarkError {
    /// The handle names no open mark (stale, or already closed).
    NoMark,
    /// Close was asked for a mark that is not the newest.
    NotNewest,
    /// A record at this record offset is malformed (verify-class failure).
    Corrupt(u32),
    /// The restore target refused the record at this offset.
    Target(u32),
    /// A capacity ran out (the keep output).
    Capacity(CapacityExceeded),
    /// The `Full` log refused the mark's [`FullMark`]: the ring wrapped past
    /// it (a `Full` mark older than the ring's N rows), checked before any
    /// store byte is restored (14 "`Full` journal ring").
    FullLog(FullLogError),
}

// ---------------------------------------------------------------- marks

/// What a mark saves of 04's control header and decision record (03 "Undo marks").
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct MarkState {
    /// The control header's `top`.
    pub top: u16,
    /// The control header's `used`.
    pub used: u16,
    /// The control header's `depth`.
    pub depth: u8,
    /// The control flags.
    pub cflags: u8,
    /// The 8-byte decision record.
    pub decision: [u8; 8],
}

impl MarkState {
    /// The state a mark recorded.
    pub const fn of(m: &Mark) -> Self {
        Self {
            top: m.top,
            used: m.used,
            depth: m.depth,
            cflags: m.cflags,
            decision: m.decision,
        }
    }
}

/// A frame's 4-byte name for its mark (glossary: undo mark): the stack index
/// in the low byte and the mark's buffer offset in the high 24 bits.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MarkHandle(pub u32);

impl MarkHandle {
    const fn new(index: usize, at: u32) -> Self {
        Self(index as u32 | at << 8)
    }
    const fn index(self) -> usize {
        (self.0 & 0xff) as usize
    }
    const fn at(self) -> u32 {
        self.0 >> 8
    }
}

/// Where rollback writes prior bytes back.
pub trait UndoTarget {
    /// Restores `prior` at the record's (region, target, offset); false refuses it.
    fn restore(&mut self, rec: &UndoRec, prior: &[u8]) -> bool;
}

impl<F: FnMut(&UndoRec, &[u8]) -> bool> UndoTarget for F {
    fn restore(&mut self, rec: &UndoRec, prior: &[u8]) -> bool {
        self(rec, prior)
    }
}

/// A flat byte region of fixed-size records: a record's bytes start at
/// `target * stride + offset`; the region code is not consulted.
#[derive(Debug)]
pub struct Flat<'a> {
    /// The region's bytes.
    pub bytes: &'a mut [u8],
    /// Bytes per record.
    pub stride: usize,
}

impl UndoTarget for Flat<'_> {
    fn restore(&mut self, rec: &UndoRec, prior: &[u8]) -> bool {
        let at = rec.target as usize * self.stride + rec.offset as usize;
        match self.bytes.get_mut(at..at + prior.len()) {
            Some(dst) => {
                dst.copy_from_slice(prior);
                true
            }
            None => false,
        }
    }
}

// ---------------------------------------------------------------- buffer

const fn pad8(n: usize) -> usize {
    (n + 7) & !7
}

/// The mark buffer: a store region of `LEN` bytes plus four marks (D6).
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MarkBuffer<const LEN: usize = MARK_BUFFER_BYTES> {
    bytes: [u8; LEN],
    marks: [Mark; MAX_MARKS],
}

const _: () =
    assert!(core::mem::size_of::<MarkBuffer>() == MARK_BUFFER_BYTES + MAX_MARKS * Mark::SIZE);
const _: () = assert!(Mark::SIZE == 24 && UndoRec::SIZE == 8);

impl<const LEN: usize> MarkBuffer<LEN> {
    const VALID: () = assert!(
        LEN.is_multiple_of(8)
            && LEN > CURSOR_BYTES
            && LEN - CURSOR_BYTES < 1 << 24
            && (LEN - CURSOR_BYTES) / UndoRec::SIZE <= SEG * SEG,
        "mark buffer length: a multiple of 8, above the cursor, records addressable by a handle's 24 bits, at most SEG x SEG records"
    );

    /// Record bytes the buffer can hold.
    pub const CAPACITY: usize = LEN - CURSOR_BYTES;

    /// The empty buffer: every byte zero.
    pub const ZERO: Self = {
        let () = Self::VALID;
        Self {
            bytes: [0; LEN],
            marks: [Mark::ZERO; MAX_MARKS],
        }
    };

    /// Record bytes in use.
    pub const fn head(&self) -> usize {
        u32::from_le_bytes([self.bytes[0], self.bytes[1], self.bytes[2], self.bytes[3]]) as usize
    }

    fn set_head(&mut self, h: usize) {
        let b = (h as u32).to_le_bytes();
        if let Some(d) = self.bytes.get_mut(..4) {
            d.copy_from_slice(&b);
        }
    }

    /// Marks open.
    pub const fn open_marks(&self) -> usize {
        self.bytes[OPEN_AT] as usize
    }

    /// True while any mark or a bare savepoint is open, so writes are
    /// journalled: the one branch `emit` pays per event.
    pub const fn is_open(&self) -> bool {
        self.bytes[OPEN_AT] | self.bytes[BARE_AT] != 0
    }

    /// Record bytes free.
    pub const fn free(&self) -> usize {
        Self::CAPACITY - self.head()
    }

    /// The open mark at stack `index` (0 is the oldest).
    pub fn mark(&self, index: usize) -> Option<&Mark> {
        self.marks.get(..self.open_marks())?.get(index)
    }

    /// The newest open mark's handle.
    pub fn newest(&self) -> Option<MarkHandle> {
        let i = self.open_marks().checked_sub(1)?;
        let m = self.marks.get(i)?;
        Some(MarkHandle::new(i, m.buffer_at))
    }

    /// The records' bytes, relative offsets from 0.
    fn rec(&self) -> &[u8] {
        self.bytes.get(CURSOR_BYTES..).unwrap_or(&[])
    }

    fn rec_mut(&mut self) -> &mut [u8] {
        self.bytes.get_mut(CURSOR_BYTES..).unwrap_or(&mut [])
    }

    /// `len` record bytes from record offset `at`, if the buffer holds them.
    fn rec_span_mut(&mut self, at: usize, len: usize) -> Option<&mut [u8]> {
        self.bytes
            .get_mut(CURSOR_BYTES + at..CURSOR_BYTES + at + len)
    }

    /// The open savepoint's frame line: control-stack bytes below it are
    /// saved before a write while it is open, as below a mark's `used`
    /// (03 "Savepoints"). Zero with none open.
    pub const fn save_used(&self) -> usize {
        u16::from_le_bytes([self.bytes[SAVE_USED_AT], self.bytes[SAVE_USED_AT + 1]]) as usize
    }

    fn reserve(&mut self, need: usize) -> Result<usize, CapacityExceeded> {
        let free = self.free();
        if need > free {
            return Err(CapacityExceeded {
                what: Capacity::Undo,
                need: need as u32,
                free: free as u32,
            });
        }
        Ok(self.head())
    }

    fn write_header(&mut self, at: usize, rec: &UndoRec) {
        let (t, o, e) = (
            rec.target.to_le_bytes(),
            rec.offset.to_le_bytes(),
            rec.event.to_le_bytes(),
        );
        let h = [rec.region, rec.len, t[0], t[1], o[0], o[1], e[0], e[1]];
        if let Some(d) = self.rec_span_mut(at, UndoRec::SIZE) {
            d.copy_from_slice(&h);
        }
    }

    fn read_header(&self, at: usize) -> UndoRec {
        match self.rec().get(at..at + UndoRec::SIZE) {
            Some(&[region, len, t0, t1, o0, o1, e0, e1]) => UndoRec {
                region,
                len,
                target: u16::from_le_bytes([t0, t1]),
                offset: u16::from_le_bytes([o0, o1]),
                event: u16::from_le_bytes([e0, e1]),
            },
            // A header the buffer does not hold names no region: no record.
            _ => UndoRec {
                region: u8::MAX,
                len: 0,
                target: 0,
                offset: 0,
                event: 0,
            },
        }
    }

    /// Pushes a keep record: the final `events` of a mana ability rollback may
    /// not reverse, re-emitted in order after the bytes are restored (CR 734.1).
    /// Ok(false) when no mark is open. Overflow changes nothing.
    pub fn push_keep(&mut self, event: u16, events: &[Event]) -> Result<bool, CapacityExceeded> {
        if !self.is_open() {
            return Ok(false);
        }
        if events.len() > MAX_PRIOR {
            let need = events.len() as u32;
            return Err(CapacityExceeded {
                what: Capacity::Record,
                need,
                free: MAX_PRIOR as u32,
            });
        }
        let at = self.reserve(UndoRec::SIZE + KEEP_BYTES * events.len())?;
        // The owner: the newest open mark. `target` and `offset` hold
        // its handle, low half first.
        let owner = self.newest().map_or(0, |m| m.0);
        let h = UndoRec {
            region: region::KEEP,
            len: events.len() as u8,
            target: owner as u16,
            offset: (owner >> 16) as u16,
            event,
        };
        self.write_header(at, &h);
        for (i, e) in events.iter().enumerate() {
            let p = at + UndoRec::SIZE + i * KEEP_BYTES;
            if let Some(d) = self.rec_span_mut(p, KEEP_BYTES) {
                d.copy_from_slice(&e.to_bytes());
            }
        }
        self.set_head(at + UndoRec::SIZE + KEEP_BYTES * events.len());
        Ok(true)
    }

    /// Pushes a slice of a kept `Shuffle`'s order (at most 127 words) after
    /// its keep record: `index` is the event's index in that record, `offset`
    /// the slice's first word in the order. Ok(false) when no mark is open.
    pub fn push_keep_data(
        &mut self,
        index: u16,
        offset: u16,
        words: &[u16],
    ) -> Result<bool, CapacityExceeded> {
        if !self.is_open() {
            return Ok(false);
        }
        let len = 2 * words.len();
        if len > MAX_PRIOR {
            return Err(CapacityExceeded {
                what: Capacity::Record,
                need: len as u32,
                free: MAX_PRIOR as u32,
            });
        }
        let at = self.reserve(UndoRec::SIZE + pad8(len))?;
        let h = UndoRec {
            region: region::KEEP_DATA,
            len: len as u8,
            target: index,
            offset,
            event: 0,
        };
        self.write_header(at, &h);
        let p = at + UndoRec::SIZE;
        if let Some(d) = self.rec_span_mut(p, pad8(len)) {
            d.fill(0);
        }
        for (i, w) in words.iter().enumerate() {
            let p = at + UndoRec::SIZE + 2 * i;
            if let Some(d) = self.rec_span_mut(p, 2) {
                d.copy_from_slice(&w.to_le_bytes());
            }
        }
        self.set_head(at + UndoRec::SIZE + pad8(len));
        Ok(true)
    }

    /// Pushes the `Full` journal mark right after the newest mark opened, so
    /// rollback can hand it back ([`MarkBuffer::full_mark`]). Ok(false) when no
    /// mark is open. Overflow changes nothing.
    pub fn push_full(&mut self, m: &FullMark) -> Result<bool, CapacityExceeded> {
        if !self.is_open() {
            return Ok(false);
        }
        let at = self.reserve(UndoRec::SIZE + FULL_BYTES)?;
        let h = UndoRec {
            region: region::FULL,
            len: FULL_BYTES as u8,
            target: 0,
            offset: 0,
            event: 0,
        };
        self.write_header(at, &h);
        let p = at + UndoRec::SIZE;
        if let Some(d) = self.rec_span_mut(p, FULL_BYTES) {
            d.copy_from_slice(&full_to_bytes(m));
        }
        self.set_head(at + UndoRec::SIZE + FULL_BYTES);
        Ok(true)
    }

    /// The `Full` journal mark saved for mark `h`: the record at the mark's
    /// offset when it is a [`region::FULL`] record.
    pub fn full_mark(&self, h: MarkHandle) -> Option<FullMark> {
        let i = self.resolve(h).ok()?;
        let at = self.marks.get(i)?.buffer_at as usize;
        if at + UndoRec::SIZE + FULL_BYTES > self.head() {
            return None;
        }
        let hd = self.read_header(at);
        // The record must be a whole `FullMark`.
        (hd.region == region::FULL && hd.len as usize == FULL_BYTES)
            .then(|| full_from_bytes(self.rec().get(at + UndoRec::SIZE..).unwrap_or(&[])))
    }

    /// Copies `src` into this buffer as a fork does (14 "Store slab fork";
    /// P11): the cursor, the mark records and the record bytes below `src`'s
    /// head. Bytes past the head are dead: no record reads them before a
    /// push writes them, so this buffer then behaves byte for byte as a
    /// whole copy of `src` ([`MarkBuffer::live_eq`]).
    pub fn fork_from(&mut self, src: &Self) {
        let n = (CURSOR_BYTES + src.head()).min(LEN);
        if let (Some(d), Some(s)) = (self.bytes.get_mut(..n), src.bytes.get(..n)) {
            d.copy_from_slice(s);
        }
        self.marks = src.marks;
    }

    /// Whether two buffers hold the same live state: cursor, open marks and
    /// record bytes below the head (dead bytes past it are not compared).
    pub fn live_eq(&self, other: &Self) -> bool {
        let n = (CURSOR_BYTES + self.head()).min(LEN);
        self.bytes.get(..n) == other.bytes.get(..n)
            && self.head() == other.head()
            && self.marks.get(..self.open_marks()) == other.marks.get(..other.open_marks())
    }

    /// Drops every record pushed after `head` (a failed emit's partial
    /// records; `head` is a value [`MarkBuffer::head`] returned). No-op past the head.
    pub fn truncate_to(&mut self, head: usize) {
        if head < self.head() {
            self.truncate(head);
        }
    }

    /// The bytes of the record at `at`, header included; `None` past `end`.
    fn record_size(&self, at: usize, end: usize) -> Option<usize> {
        if at + UndoRec::SIZE > end {
            return None;
        }
        // Region and length only: the size needs no whole header (P10).
        let (reg, len) = match self.rec().get(at..at + 2) {
            Some(&[r, l]) => (r, l as usize),
            _ => return None,
        };
        let body = if reg == region::KEEP {
            KEEP_BYTES * len
        } else {
            pad8(len)
        };
        let size = UndoRec::SIZE + body;
        (reg <= region::LAST && at + size <= end).then_some(size)
    }
}

impl<const LEN: usize> Default for MarkBuffer<LEN> {
    fn default() -> Self {
        Self::ZERO
    }
}
