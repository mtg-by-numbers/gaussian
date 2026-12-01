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

mod wire;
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

/// `UndoRec::region` codes, in the order 03's undo-record layout lists them.
pub mod region {
    /// Slot records.
    pub const SLOT: u8 = 0;
    /// Seat records.
    pub const SEAT: u8 = 1;
    /// The store header.
    pub const HEADER: u8 = 2;
    /// Zone order segments.
    pub const ORDER: u8 = 3;
    /// LKI records.
    pub const LKI: u8 = 4;
    /// Store pools.
    pub const POOLS: u8 = 5;
    /// The control stack.
    pub const CONTROL: u8 = 6;
    /// Continuous-effect records.
    pub const CE: u8 = 7;
    /// The pending area.
    pub const PENDING: u8 = 8;
    /// Combat rows.
    pub const COMBAT: u8 = 9;
    /// History.
    pub const HISTORY: u8 = 10;
    /// Keep records: `len` counts 16-byte events rollback re-emits (CR 734.1).
    pub const KEEP: u8 = 11;
    /// The `Full` journal mark saved beside an undo mark: one 16-byte
    /// [`FullMark`](super::FullMark) body, never restored as bytes (03, `Full` journal mark).
    pub const FULL: u8 = 12;
    /// A kept `Shuffle`'s order: u16 words after a `keep` record (03 "Keep
    /// records", CR 734.1); `target` is the event's index in its keep
    /// record, `offset` the first word's index in the order.
    pub const KEEP_DATA: u8 = 13;
}

/// Pool ids: an `UndoRec`'s `target` under region [`region::POOLS`]; its
/// `offset` is a byte offset into that pool's bytes.
pub mod pool {
    /// The slot free bitmap (u32 words).
    pub const FREE: u16 = 0;
    /// The counter spill pool's cells (12 bytes each).
    pub const COUNTER_CELLS: u16 = 1;
    /// The counter spill pool's free mask (u32 words).
    pub const COUNTER_FREE: u16 = 2;
    /// The 16 locked sets, flattened (u32 words).
    pub const LOCKED: u16 = 3;
    /// Commander damage, flattened `[victim][2 x seat + commander]` (one byte each).
    pub const CMD_DAMAGE: u16 = 4;
    /// The shield rows' `remaining` fields (u16 each, at `2 x row`; 07).
    pub const SHIELD_REMAINING: u16 = 5;
    /// The shield row free mask (u32 words).
    pub const SHIELD_FREE: u16 = 6;
    /// The targets pool's entries (ObjRef words; 05, `StackWord`).
    pub const TARGETS: u16 = 7;
    /// The targets pool's free mask (u32 words).
    pub const TARGETS_FREE: u16 = 8;
    /// The choice pool's words (05, `StackWord` pool 1).
    pub const CHOICES: u16 = 9;
    /// The choice pool's free mask (u32 words).
    pub const CHOICES_FREE: u16 = 10;
    /// Whole shield rows (16 bytes each, at `16 x row`; 07): a freed row is
    /// zeroed, so its prior bytes are saved whole (F22).
    pub const SHIELD_ROW: u16 = 11;
    /// The linked-ability records (8 bytes each, at `8 x row`; 05, CR 607).
    pub const LINKS: u16 = 12;
    /// The linked-ability free mask (u32 words).
    pub const LINKS_FREE: u16 = 13;
}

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
    FullMark {
        ring_tail: u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]),
        chain_hash: u64::from_le_bytes([b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]]),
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

/// A buffer position to undo back to without a mark level of its own
/// ([`MarkBuffer::savepoint`]; 03 "Savepoints"). It lives on the caller's
/// stack for one event batch and never across a decision.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Savepoint {
    /// The buffer head when it was opened.
    pub head: u32,
    /// The enclosing savepoint's frame line, put back on release.
    pub prev_used: u16,
    /// The control stack's `used` when it was opened.
    pub used: u16,
    /// Marks open when it was opened: a mark opened since is newer.
    pub marks: u8,
    /// Whether it is bare: opened with no mark open ([`MarkBuffer::bare`]).
    pub bare: bool,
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
        self.bytes[..4].copy_from_slice(&b);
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
        self.marks[..self.open_marks()].get(index)
    }

    /// The newest open mark's handle.
    pub fn newest(&self) -> Option<MarkHandle> {
        let n = self.open_marks();
        (n > 0).then(|| MarkHandle::new(n - 1, self.marks[n - 1].buffer_at))
    }

    /// The records' bytes, relative offsets from 0.
    fn rec(&self) -> &[u8] {
        &self.bytes[CURSOR_BYTES..]
    }

    fn rec_mut(&mut self) -> &mut [u8] {
        &mut self.bytes[CURSOR_BYTES..]
    }

    /// The open savepoint's frame line: control-stack bytes below it are
    /// saved before a write while it is open, as below a mark's `used`
    /// (03 "Savepoints"). Zero with none open.
    pub const fn save_used(&self) -> usize {
        u16::from_le_bytes([self.bytes[SAVE_USED_AT], self.bytes[SAVE_USED_AT + 1]]) as usize
    }

    /// Opens a savepoint under the newest open mark (03 "Savepoints"): a
    /// buffer position to undo back to, with no mark level of its own.
    /// `used` is the control stack's `used` now. `None` with no mark open
    /// (nothing is recorded then: open a mark instead).
    pub fn savepoint(&mut self, used: u16) -> Option<Savepoint> {
        if !self.is_open() {
            return None;
        }
        Some(self.open_savepoint(used, false))
    }

    fn open_savepoint(&mut self, used: u16, bare: bool) -> Savepoint {
        let sp = Savepoint {
            head: self.head() as u32,
            prev_used: self.save_used() as u16,
            used,
            marks: self.open_marks() as u8,
            bare,
        };
        self.bytes[SAVE_USED_AT..SAVE_USED_AT + 2].copy_from_slice(&used.to_le_bytes());
        sp
    }

    /// Opens a savepoint whether or not a mark is open (03 "Savepoints"):
    /// under a mark, [`Self::savepoint`]; with none, a **bare** savepoint,
    /// which keeps records for its own lifetime without taking a mark level.
    /// Releasing a bare savepoint drops its records with one truncate.
    pub fn bare(&mut self, used: u16) -> Savepoint {
        if self.is_open() {
            return self.open_savepoint(used, false);
        }
        self.bytes[BARE_AT] = 1;
        self.open_savepoint(used, true)
    }

    /// Releases savepoint `sp`: its records stay, owned by the newest mark.
    /// A bare one's records are dropped (no mark owns them), unless a mark
    /// was opened since: they then lie below it, owned by none, until that
    /// mark closes and the buffer empties.
    pub fn release(&mut self, sp: Savepoint) {
        self.bytes[SAVE_USED_AT..SAVE_USED_AT + 2].copy_from_slice(&sp.prev_used.to_le_bytes());
        if sp.bare {
            self.bytes[BARE_AT] = 0;
            if self.open_marks() == 0 {
                self.truncate(sp.head as usize);
            }
        }
    }

    /// Undoes back to savepoint `sp` (03 "Savepoints"): restores every
    /// record pushed since it through `target`, newest first, truncates the
    /// buffer to it and releases it; marks opened since it are closed (their
    /// records were restored with the rest), older marks are untouched. Keep records
    /// since it are dropped, not re-emitted: the batch they came in is
    /// undone whole. A malformed record fails before any byte is restored.
    pub fn rollback_to<T: UndoTarget>(
        &mut self,
        sp: Savepoint,
        target: &mut T,
    ) -> Result<(), MarkError> {
        let (start, end) = (sp.head as usize, self.head());
        if start > end || !self.is_open() {
            return Err(MarkError::NoMark);
        }
        // `restore_range` walks every record before it restores one.
        self.restore_range(start, end, target)?;
        self.truncate(start);
        let keep = (sp.marks as usize).min(self.open_marks());
        for m in self.marks.iter_mut().skip(keep) {
            *m = Mark::ZERO;
        }
        self.bytes[OPEN_AT] = keep as u8;
        self.release(sp);
        Ok(())
    }

    /// Opens a mark recording `state` (04's control header and decision record
    /// as they stand); records pushed after it belong to it (CR 601.2a, 602.2a).
    pub fn open(&mut self, state: MarkState) -> Result<MarkHandle, CapacityExceeded> {
        let n = self.open_marks();
        if n >= MAX_MARKS {
            return Err(CapacityExceeded {
                what: Capacity::Marks,
                need: 1,
                free: 0,
            });
        }
        let at = self.head() as u32;
        self.marks[n] = Mark {
            buffer_at: at,
            top: state.top,
            used: state.used,
            depth: state.depth,
            cflags: state.cflags,
            decision: state.decision,
            reserve: [0; 6],
        };
        self.bytes[OPEN_AT] = n as u8 + 1;
        Ok(MarkHandle::new(n, at))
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
        self.rec_mut()[at..at + UndoRec::SIZE].copy_from_slice(&h);
    }

    fn read_header(&self, at: usize) -> UndoRec {
        let r = self.rec();
        UndoRec {
            region: r[at],
            len: r[at + 1],
            target: u16::from_le_bytes([r[at + 2], r[at + 3]]),
            offset: u16::from_le_bytes([r[at + 4], r[at + 5]]),
            event: u16::from_le_bytes([r[at + 6], r[at + 7]]),
        }
    }

    /// Pushes one record: `rec`'s region, target, offset and event index, and
    /// the `prior` bytes the write is about to replace (`len` is set from it;
    /// storage is padded to 8 with zeros). Ok(false) when no mark is open:
    /// nothing needs keeping. Overflow changes nothing.
    pub fn push(&mut self, rec: UndoRec, prior: &[u8]) -> Result<bool, CapacityExceeded> {
        if !self.is_open() {
            return Ok(false);
        }
        if prior.len() > MAX_PRIOR || rec.region >= region::KEEP {
            let need = prior.len() as u32;
            return Err(CapacityExceeded {
                what: Capacity::Record,
                need,
                free: MAX_PRIOR as u32,
            });
        }
        let at = self.reserve(UndoRec::SIZE + pad8(prior.len()))?;
        self.write_header(
            at,
            &UndoRec {
                len: prior.len() as u8,
                ..rec
            },
        );
        let p = at + UndoRec::SIZE;
        let end = p + pad8(prior.len());
        // The pad is zeroed (one 8-byte store under the record's last word):
        // a live record holds no byte a fork left behind.
        if end > p {
            self.rec_mut()[end - 8..end].copy_from_slice(&[0; 8]);
        }
        self.rec_mut()[p..p + prior.len()].copy_from_slice(prior);
        self.set_head(at + UndoRec::SIZE + pad8(prior.len()));
        Ok(true)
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
        // The owner: the newest open mark (F5). `target` and `offset` hold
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
            self.rec_mut()[p..p + KEEP_BYTES].copy_from_slice(&e.to_bytes());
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
        self.rec_mut()[p..p + pad8(len)].fill(0);
        for (i, w) in words.iter().enumerate() {
            let p = at + UndoRec::SIZE + 2 * i;
            self.rec_mut()[p..p + 2].copy_from_slice(&w.to_le_bytes());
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
        self.rec_mut()[p..p + FULL_BYTES].copy_from_slice(&full_to_bytes(m));
        self.set_head(at + UndoRec::SIZE + FULL_BYTES);
        Ok(true)
    }

    /// The `Full` journal mark saved for mark `h`: the record at the mark's
    /// offset when it is a [`region::FULL`] record.
    pub fn full_mark(&self, h: MarkHandle) -> Option<FullMark> {
        let i = self.resolve(h).ok()?;
        let at = self.marks[i].buffer_at as usize;
        if at + UndoRec::SIZE + FULL_BYTES > self.head() {
            return None;
        }
        let hd = self.read_header(at);
        // The record must be a whole `FullMark` (REVIEW-220 F6).
        (hd.region == region::FULL && hd.len as usize == FULL_BYTES)
            .then(|| full_from_bytes(&self.rec()[at + UndoRec::SIZE..]))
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
        (reg <= region::KEEP_DATA && at + size <= end).then_some(size)
    }

    fn resolve(&self, h: MarkHandle) -> Result<usize, MarkError> {
        let i = h.index();
        if i >= self.open_marks() || self.marks[i].buffer_at != h.at() {
            return Err(MarkError::NoMark);
        }
        Ok(i)
    }

    /// The live keep events and kept order words between `start` and `end`
    /// for a rollback to mark `i` ([`Self::keep_live`]); a malformed record fails.
    fn count_keeps(&self, i: usize, start: usize, end: usize) -> Result<(usize, usize), MarkError> {
        let (mut at, mut nkeep, mut nwords, mut live) = (start, 0usize, 0usize, false);
        while at < end {
            let size = self
                .record_size(at, end)
                .ok_or(MarkError::Corrupt(at as u32))?;
            let hd = self.read_header(at);
            if hd.region == region::KEEP {
                live = self.keep_live(&hd, i);
                nkeep += if live { hd.len as usize } else { 0 };
            }
            if hd.region == region::KEEP_DATA && live {
                nwords += hd.len as usize / 2;
            }
            at += size;
        }
        Ok((nkeep, nwords))
    }

    /// Copies the live keep events, oldest first, to `keeps` and their kept
    /// orders to `words` ([`Self::count_keeps`] sized both).
    fn copy_keeps(
        &self,
        i: usize,
        start: usize,
        end: usize,
        keeps: &mut [Event],
        words: &mut [u16],
    ) -> Result<(), MarkError> {
        let (mut at, mut k, mut base, mut w) = (start, 0usize, 0usize, 0usize);
        let mut live = false;
        while at < end {
            let size = self
                .record_size(at, end)
                .ok_or(MarkError::Corrupt(at as u32))?;
            let hd = self.read_header(at);
            if hd.region == region::KEEP {
                live = self.keep_live(&hd, i);
            }
            if !live {
                at += size;
                continue;
            }
            if hd.region == region::KEEP_DATA {
                let e = base + hd.target as usize;
                if hd.offset == 0
                    && e < k
                    && let Some(x) = keeps.get_mut(e)
                {
                    *x = x.with_c(w as u32);
                }
                let body = self.rec().get(at + UndoRec::SIZE..).unwrap_or(&[]);
                for pair in body.as_chunks::<2>().0.iter().take(hd.len as usize / 2) {
                    if let Some(x) = words.get_mut(w) {
                        *x = u16::from_le_bytes(*pair);
                    }
                    w += 1;
                }
            }
            if hd.region == region::KEEP {
                base = k;
                let body = self.rec().get(at + UndoRec::SIZE..).unwrap_or(&[]);
                for row in body
                    .as_chunks::<KEEP_BYTES>()
                    .0
                    .iter()
                    .take(hd.len as usize)
                {
                    if let Some(x) = keeps.get_mut(k) {
                        *x = kept_row(row);
                    }
                    k += 1;
                }
            }
            at += size;
        }
        Ok(())
    }

    /// Whether keep record `hd` comes back from a rollback to mark `i`: its
    /// owner (the mark newest when it was pushed) is mark `i` or a newer
    /// open one. A closed mark's keeps were committed with it, so an
    /// enclosing mark rolls back to exactly its own start (D6, F5).
    fn keep_live(&self, hd: &UndoRec, i: usize) -> bool {
        let owner = u32::from(hd.target) | u32::from(hd.offset) << 16;
        let open = self.open_marks().min(MAX_MARKS);
        self.marks
            .iter()
            .enumerate()
            .take(open)
            .skip(i)
            .any(|(j, m)| MarkHandle::new(j, m.buffer_at).0 == owner)
    }

    /// Zeroes records from `from` to the head and sets the head to `from`.
    fn truncate(&mut self, from: usize) {
        let head = self.head();
        self.rec_mut()[from..head].fill(0);
        self.set_head(from);
    }

    /// Closes the newest mark (`CastCommitted`): its records stay while an
    /// older mark is open, and are dropped when none is. Its keep records
    /// stay as bytes but no rollback re-emits them ([`Self::rollback_kept`]).
    pub fn close(&mut self, h: MarkHandle) -> Result<(), MarkError> {
        let i = self.resolve(h)?;
        if i + 1 != self.open_marks() {
            return Err(MarkError::NotNewest);
        }
        self.marks[i] = Mark::ZERO;
        self.bytes[OPEN_AT] = i as u8;
        if i == 0 {
            self.truncate(0);
        }
        Ok(())
    }

    /// Rolls back to mark `h` (CR 734.1): restores every record's prior bytes
    /// through `target`, newest first; copies the keep records' events, in
    /// order, to the front of `keeps` for the caller to re-emit; truncates the
    /// buffer to the mark; closes `h` and every newer mark. Returns the mark's
    /// [`MarkState`] (control header and decision record to restore) and the
    /// number of keep events. Malformed records or a short `keeps` fail before
    /// any byte is restored.
    pub fn rollback<T: UndoTarget>(
        &mut self,
        h: MarkHandle,
        target: &mut T,
        keeps: &mut [Event],
    ) -> Result<(MarkState, usize), MarkError> {
        self.rollback_kept(h, target, keeps, &mut [])
    }

    /// [`MarkBuffer::rollback`], also copying each kept `Shuffle`'s order
    /// ([`region::KEEP_DATA`]) into `words` and pointing that keep event's
    /// `c` at it, so the order survives the decision that `Scratch` does not
    /// (D2). A short `words` fails before any byte is restored.
    pub fn rollback_kept<T: UndoTarget>(
        &mut self,
        h: MarkHandle,
        target: &mut T,
        keeps: &mut [Event],
        words: &mut [u16],
    ) -> Result<(MarkState, usize), MarkError> {
        let i = self.resolve(h)?;
        let start = self.marks[i].buffer_at as usize;
        let end = self.head();

        // Validate and count keep events.
        let (nkeep, nwords) = self.count_keeps(i, start, end)?;
        if nwords > words.len() {
            let ce = CapacityExceeded {
                what: Capacity::KeepOut,
                need: nwords as u32,
                free: words.len() as u32,
            };
            return Err(MarkError::Capacity(ce));
        }
        if nkeep > keeps.len() {
            let ce = CapacityExceeded {
                what: Capacity::KeepOut,
                need: nkeep as u32,
                free: keeps.len() as u32,
            };
            return Err(MarkError::Capacity(ce));
        }

        self.restore_range(start, end, target)?;

        // Keep events, oldest first.
        self.copy_keeps(i, start, end, keeps, words)?;

        let state = MarkState::of(&self.marks[i]);
        self.truncate(start);
        for m in &mut self.marks[i..] {
            *m = Mark::ZERO;
        }
        self.bytes[OPEN_AT] = i as u8;
        Ok((state, nkeep))
    }

    /// Restores the prior bytes of every record from `start` to `end` through
    /// `target`, newest first; keep, keep-data and `Full` records restore
    /// nothing. Linear in the records (F38): one forward walk validates every
    /// record before any byte is restored and keeps the first [`SEG`] record
    /// offsets, which is the whole range in every search step. A longer range
    /// takes checkpoints every `stride` records (at most [`SEG`] of them), then
    /// walks each segment forward once and restores it backward. No allocation.
    #[inline(always)]
    fn restore_range<T: UndoTarget>(
        &self,
        start: usize,
        end: usize,
        target: &mut T,
    ) -> Result<(), MarkError> {
        let mut seg = [0u32; SEG];
        let n = self.walk(start, end, usize::MAX, 1, &mut seg)?;
        if n <= SEG {
            return self.restore_seg(seg.get(..n).unwrap_or(&[]), target);
        }
        let stride = n.div_ceil(SEG);
        let mut checks = [0u32; SEG];
        self.walk(start, end, usize::MAX, stride, &mut checks)?;
        for c in (0..n.div_ceil(stride)).rev() {
            let from = checks.get(c).copied().unwrap_or(0) as usize;
            let k = self.walk(from, end, stride, 1, &mut seg)?;
            self.restore_seg(seg.get(..k.min(SEG)).unwrap_or(&[]), target)?;
        }
        Ok(())
    }

    /// Walks at most `max` records forward from `at` to `end`, writing the
    /// offset of every `every`-th one to `out` while it has room; returns the
    /// records walked. A malformed record fails.
    fn walk(
        &self,
        mut at: usize,
        end: usize,
        max: usize,
        every: usize,
        out: &mut [u32],
    ) -> Result<usize, MarkError> {
        let mut n = 0usize;
        while at < end && n < max {
            if n.is_multiple_of(every)
                && let Some(x) = out.get_mut(n / every)
            {
                *x = at as u32;
            }
            n += 1;
            at += self
                .record_size(at, end)
                .ok_or(MarkError::Corrupt(at as u32))?;
        }
        Ok(n)
    }

    /// Restores the records at `offs`, last first: one header read and one
    /// prior-byte slice per record.
    fn restore_seg<T: UndoTarget>(&self, offs: &[u32], target: &mut T) -> Result<(), MarkError> {
        for &o in offs.iter().rev() {
            let off = o as usize;
            let hd = self.read_header(off);
            if hd.region >= region::KEEP {
                continue;
            }
            let p = off + UndoRec::SIZE;
            let prior = self.rec().get(p..p + hd.len as usize);
            if !prior.is_some_and(|b| target.restore(&hd, b)) {
                return Err(MarkError::Target(off as u32));
            }
        }
        Ok(())
    }
}

/// Record offsets one rollback segment holds; a buffer holds at most
/// `SEG x SEG` records, so at most `SEG` checkpoints cover any range (F38).
const SEG: usize = 128;

/// A keep record's row. A kept shuffle's order offset is rewritten by its
/// first data record; an empty library's has none, so it reads 0 (F3).
fn kept_row(row: &[u8; KEEP_BYTES]) -> Event {
    let ev = Event::from_bytes(row);
    if ev.event_kind() == Some(crate::event::EventKind::Shuffle) {
        ev.with_c(0)
    } else {
        ev
    }
}

impl<const LEN: usize> Default for MarkBuffer<LEN> {
    fn default() -> Self {
        Self::ZERO
    }
}

/// A mark buffer of any length, as `emit` sees it: the four-seat and the
/// eight-seat stores hold buffers of different lengths, each sized from its
/// own worst case (01 "Bookkeeping worst cases"), and `emit`'s regions take
/// either. Each method is [`MarkBuffer`]'s method of the same name.
pub trait MarkOps: Copy {
    /// [`MarkBuffer::head`].
    fn head(&self) -> usize;
    /// [`MarkBuffer::open_marks`].
    fn open_marks(&self) -> usize;
    /// [`MarkBuffer::is_open`].
    fn is_open(&self) -> bool;
    /// [`MarkBuffer::save_used`].
    fn save_used(&self) -> usize;
    /// [`MarkBuffer::savepoint`].
    fn savepoint(&mut self, used: u16) -> Option<Savepoint>;
    /// [`MarkBuffer::release`].
    fn release(&mut self, sp: Savepoint);
    /// [`MarkBuffer::bare`].
    fn bare(&mut self, used: u16) -> Savepoint;
    /// [`MarkBuffer::rollback_to`].
    fn rollback_to<T: UndoTarget>(
        &mut self,
        sp: Savepoint,
        target: &mut T,
    ) -> Result<(), MarkError>;
    /// [`MarkBuffer::mark`].
    fn mark(&self, index: usize) -> Option<&Mark>;
    /// [`MarkBuffer::open`].
    fn open(&mut self, state: MarkState) -> Result<MarkHandle, CapacityExceeded>;
    /// [`MarkBuffer::push`].
    fn push(&mut self, rec: UndoRec, prior: &[u8]) -> Result<bool, CapacityExceeded>;
    /// [`MarkBuffer::push_keep`].
    fn push_keep(&mut self, event: u16, events: &[Event]) -> Result<bool, CapacityExceeded>;
    /// [`MarkBuffer::push_keep_data`].
    fn push_keep_data(
        &mut self,
        index: u16,
        offset: u16,
        words: &[u16],
    ) -> Result<bool, CapacityExceeded>;
    /// [`MarkBuffer::push_full`].
    fn push_full(&mut self, m: &FullMark) -> Result<bool, CapacityExceeded>;
    /// [`MarkBuffer::full_mark`].
    fn full_mark(&self, h: MarkHandle) -> Option<FullMark>;
    /// [`MarkBuffer::truncate_to`].
    fn truncate_to(&mut self, head: usize);
    /// [`MarkBuffer::close`].
    fn close(&mut self, h: MarkHandle) -> Result<(), MarkError>;
    /// [`MarkBuffer::rollback_kept`].
    fn rollback_kept<T: UndoTarget>(
        &mut self,
        h: MarkHandle,
        target: &mut T,
        keeps: &mut [Event],
        words: &mut [u16],
    ) -> Result<(MarkState, usize), MarkError>;
}

impl<const LEN: usize> MarkOps for MarkBuffer<LEN> {
    fn head(&self) -> usize {
        Self::head(self)
    }
    fn open_marks(&self) -> usize {
        Self::open_marks(self)
    }
    fn is_open(&self) -> bool {
        Self::is_open(self)
    }
    fn save_used(&self) -> usize {
        Self::save_used(self)
    }
    fn savepoint(&mut self, used: u16) -> Option<Savepoint> {
        Self::savepoint(self, used)
    }
    fn release(&mut self, sp: Savepoint) {
        Self::release(self, sp);
    }
    fn bare(&mut self, used: u16) -> Savepoint {
        Self::bare(self, used)
    }
    fn rollback_to<T: UndoTarget>(
        &mut self,
        sp: Savepoint,
        target: &mut T,
    ) -> Result<(), MarkError> {
        Self::rollback_to(self, sp, target)
    }
    fn mark(&self, index: usize) -> Option<&Mark> {
        Self::mark(self, index)
    }
    fn open(&mut self, state: MarkState) -> Result<MarkHandle, CapacityExceeded> {
        Self::open(self, state)
    }
    fn push(&mut self, rec: UndoRec, prior: &[u8]) -> Result<bool, CapacityExceeded> {
        Self::push(self, rec, prior)
    }
    fn push_keep(&mut self, event: u16, events: &[Event]) -> Result<bool, CapacityExceeded> {
        Self::push_keep(self, event, events)
    }
    fn push_keep_data(
        &mut self,
        index: u16,
        offset: u16,
        words: &[u16],
    ) -> Result<bool, CapacityExceeded> {
        Self::push_keep_data(self, index, offset, words)
    }
    fn push_full(&mut self, m: &FullMark) -> Result<bool, CapacityExceeded> {
        Self::push_full(self, m)
    }
    fn full_mark(&self, h: MarkHandle) -> Option<FullMark> {
        Self::full_mark(self, h)
    }
    fn truncate_to(&mut self, head: usize) {
        Self::truncate_to(self, head);
    }
    fn close(&mut self, h: MarkHandle) -> Result<(), MarkError> {
        Self::close(self, h)
    }
    fn rollback_kept<T: UndoTarget>(
        &mut self,
        h: MarkHandle,
        target: &mut T,
        keeps: &mut [Event],
        words: &mut [u16],
    ) -> Result<(MarkState, usize), MarkError> {
        Self::rollback_kept(self, h, target, keeps, words)
    }
}
