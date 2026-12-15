//! The undo mark's lifecycle, split out of `journal.rs` (the file-size rule):
//! `open` takes a mark level (CR 601.2a, 602.2a), `close` gives the newest one
//! back, and `resolve`/`truncate` are the two helpers they share with the
//! rollback below them.
//!
//! Design: [03-events-journal.md](../../../../docs/hld/03-events-journal.md).

use super::{
    Capacity, CapacityExceeded, Mark, MarkBuffer, MarkError, MarkHandle, MarkState, OPEN_AT,
    SAVE_USED_AT,
};

/// Bit in `Mark.reserve[2]` set on a caller `Undo` mark opened over an
/// existing game mark (e.g., search `Child::Mark` at a mid-cast or mid-combat
/// root). `Mark.reserve[3]` holds the bitmask of older marks deferred-closed
/// while this caller mark is on top; rolling back this caller mark zeroes it
/// and restores every older mark untouched.
const CALLER_OVER_MARK: u8 = 1 << 0;

impl<const LEN: usize> MarkBuffer<LEN> {
    /// Writes cursor byte `at` (`OPEN_AT` or `BARE_AT`): one of the private
    /// cursor offsets, all below `CURSOR_BYTES`, which [`Self::VALID`] keeps
    /// under `LEN`, so no indexing panic path is reached.
    #[inline(always)]
    pub(super) fn set_cursor(&mut self, at: usize, v: u8) {
        if let Some(b) = self.bytes.get_mut(at) {
            *b = v;
        }
    }

    /// Opens a mark recording `state` (04's control header and decision record
    /// as they stand); records pushed after it belong to it (CR 601.2a, 602.2a).
    ///
    /// Saves the current 2-byte `SAVE_USED_AT` line in `Mark.reserve[0..2]`
    /// (pre-approved reserve bytes) so rolling back to this mark restores the
    /// enclosing savepoint line (#1456 item 8).
    #[inline]
    pub fn open(&mut self, state: MarkState) -> Result<MarkHandle, CapacityExceeded> {
        self.open_with_flag::<false>(state)
    }

    /// Opens a caller `Undo` mark recording `state`; when an older mark is
    /// already open (`open_marks() > 0`), sets [`CALLER_OVER_MARK`] in
    /// `Mark.reserve[2]` so game-frame closes of marks below it defer until
    /// this mark rolls back rather than failing with [`MarkError::NotNewest`].
    #[inline]
    pub fn open_caller(&mut self, state: MarkState) -> Result<MarkHandle, CapacityExceeded> {
        self.open_with_flag::<true>(state)
    }

    #[inline(always)]
    fn open_with_flag<const CALLER: bool>(
        &mut self,
        state: MarkState,
    ) -> Result<MarkHandle, CapacityExceeded> {
        let n = self.open_marks();
        let at = self.head() as u32;
        let [lo, hi] = (self.save_used() as u16).to_le_bytes();
        let flag = if CALLER && n != 0 {
            CALLER_OVER_MARK
        } else {
            0
        };
        match self.marks.get_mut(n) {
            Some(m) => {
                *m = Mark {
                    buffer_at: at,
                    top: state.top,
                    used: state.used,
                    depth: state.depth,
                    cflags: state.cflags,
                    decision: state.decision,
                    reserve: [lo, hi, flag, 0, 0, 0],
                };
                self.set_cursor(OPEN_AT, n as u8 + 1);
                Ok(MarkHandle::new(n, at))
            }
            // `n` is past the stack: the buffer is full.
            None => Err(CapacityExceeded {
                what: Capacity::Marks,
                need: 1,
                free: 0,
            }),
        }
    }

    pub(super) fn resolve(&self, h: MarkHandle) -> Result<usize, MarkError> {
        let i = h.index();
        let at = self.marks.get(i).map(|m| m.buffer_at);
        if i >= self.open_marks() || at != Some(h.at()) {
            return Err(MarkError::NoMark);
        }
        Ok(i)
    }

    /// Zeroes records from `from` to the head and sets the head to `from`.
    #[inline]
    pub(super) fn truncate(&mut self, from: usize) {
        let head = self.head();
        if let Some(x) = self.rec_mut().get_mut(from..head) {
            x.fill(0);
        }
        self.set_head(from);
    }

    /// Closes the newest mark (`CastCommitted`): its records stay while an
    /// older mark is open, and are dropped when none is. Its keep records
    /// stay as bytes but no rollback re-emits them ([`Self::rollback_kept`]).
    ///
    /// Closing the outermost mark drops the savepoint line with the records:
    /// no mark is left to own it, and a bare savepoint keeps its own line
    /// ([`Self::bare`]). A replay's `MarkClose` runs this too, so it ends with
    /// the same line the live close leaves (#1428).
    pub fn close(&mut self, h: MarkHandle) -> Result<(), MarkError> {
        let i = self.resolve(h)?;
        if i + 1 != self.open_marks() {
            return Err(MarkError::NotNewest);
        }
        if let Some(m) = self.marks.get_mut(i) {
            *m = Mark::ZERO;
        }
        self.set_cursor(OPEN_AT, i as u8);
        if i == 0 && !self.is_open() {
            self.truncate(0);
            if let Some(line) = self.bytes.get_mut(SAVE_USED_AT..SAVE_USED_AT + 2) {
                line.fill(0);
            }
        }
        Ok(())
    }

    /// Whether a caller `Undo` mark sits above `h` on the mark stack.
    #[inline]
    pub fn has_caller_above(&self, h: MarkHandle) -> bool {
        let Ok(i) = self.resolve(h) else {
            return false;
        };
        self.marks
            .get(i + 1..self.open_marks())
            .is_some_and(|above| above.iter().any(|m| m.reserve[2] & CALLER_OVER_MARK != 0))
    }

    /// Closes a game frame's mark `h` under `Undo`: identical to [`Self::close`]
    /// when `h` is the newest mark, and defers closing `h` when only caller
    /// `Undo` marks (and already deferred-closed marks) sit above it, so
    /// rolling back the caller mark restores `h` byte-for-byte.
    pub fn close_game(&mut self, h: MarkHandle) -> Result<(), MarkError> {
        let i = self.resolve(h)?;
        let open = self.open_marks();
        if i + 1 == open {
            return self.close(h);
        }
        let newest_caller = (i + 1..open).rev().find(|&j| {
            self.marks
                .get(j)
                .is_some_and(|m| m.reserve[2] & CALLER_OVER_MARK != 0)
        });
        let Some(c) = newest_caller else {
            return Err(MarkError::NotNewest);
        };
        let deferred = |mb: &Self, k: usize| -> bool {
            let bit = 1u8 << k;
            (k + 1..open).any(|j| {
                mb.marks.get(j).is_some_and(|m| {
                    m.reserve[2] & CALLER_OVER_MARK != 0 && m.reserve[3] & bit != 0
                })
            })
        };
        if deferred(self, i) {
            return Err(MarkError::NoMark);
        }
        for j in i + 1..open {
            let is_caller = self
                .marks
                .get(j)
                .is_some_and(|m| m.reserve[2] & CALLER_OVER_MARK != 0);
            if !is_caller && !deferred(self, j) {
                return Err(MarkError::NotNewest);
            }
        }
        if let Some(m) = self.marks.get_mut(c) {
            m.reserve[3] |= 1u8 << i;
        }
        Ok(())
    }
}
