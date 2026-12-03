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
        let n = self.open_marks();
        let at = self.head() as u32;
        let [lo, hi] = (self.save_used() as u16).to_le_bytes();
        match self.marks.get_mut(n) {
            Some(m) => {
                *m = Mark {
                    buffer_at: at,
                    top: state.top,
                    used: state.used,
                    depth: state.depth,
                    cflags: state.cflags,
                    decision: state.decision,
                    reserve: [lo, hi, 0, 0, 0, 0],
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
}
