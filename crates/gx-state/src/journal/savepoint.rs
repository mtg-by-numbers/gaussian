//! Savepoints inside [`MarkBuffer`], split out of `journal.rs` (the file-size
//! rule): [`Savepoint`], [`MarkBuffer::savepoint`], [`MarkBuffer::bare`],
//! [`MarkBuffer::release`], and [`MarkBuffer::rollback_to`].
//!
//! Design: [03-events-journal.md](../../../../docs/hld/03-events-journal.md).

use super::{BARE_AT, Mark, MarkBuffer, MarkError, OPEN_AT, SAVE_USED_AT, UndoTarget};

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

impl<const LEN: usize> MarkBuffer<LEN> {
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

    #[inline]
    fn open_savepoint(&mut self, used: u16, bare: bool) -> Savepoint {
        let sp = Savepoint {
            head: self.head() as u32,
            prev_used: self.save_used() as u16,
            used,
            marks: self.open_marks() as u8,
            bare,
        };
        if let Some(dst) = self.bytes.get_mut(SAVE_USED_AT..SAVE_USED_AT + 2) {
            dst.copy_from_slice(&used.to_le_bytes());
        }
        sp
    }

    /// Opens a savepoint whether or not a mark is open (03 "Savepoints"):
    /// under a mark, [`Self::savepoint`]; with none, a **bare** savepoint,
    /// which keeps records for its own lifetime without taking a mark level.
    /// Releasing a bare savepoint drops its records with one truncate.
    #[inline]
    pub fn bare(&mut self, used: u16) -> Savepoint {
        if self.is_open() {
            return self.open_savepoint(used, false);
        }
        self.set_cursor(BARE_AT, 1);
        self.open_savepoint(used, true)
    }

    /// Releases savepoint `sp`: its records stay, owned by the newest mark.
    /// A bare one's records are dropped (no mark owns them), unless a mark
    /// was opened since: they then lie below it, owned by none, until that
    /// mark closes and the buffer empties.
    ///
    /// Clears `BARE_AT` first (when `sp.bare`) so `self.is_open()` reflects
    /// whether any mark or bare savepoint still owns the buffer; when none
    /// does, `SAVE_USED_AT` is zeroed rather than restoring a stale nested
    /// `sp.prev_used` (#1456 item 7).
    #[inline]
    pub fn release(&mut self, sp: Savepoint) {
        if sp.bare {
            self.set_cursor(BARE_AT, 0);
        }
        let line = if self.is_open() { sp.prev_used } else { 0u16 };
        if let Some(dst) = self.bytes.get_mut(SAVE_USED_AT..SAVE_USED_AT + 2) {
            dst.copy_from_slice(&line.to_le_bytes());
        }
        // A mark opened inside `sp` saved `sp`'s line in its reserve; with `sp`
        // gone, rolling back to that mark must restore the line put back here
        // (#1626), not a released savepoint's.
        let open = self.open_marks();
        for m in self.marks.iter_mut().take(open).skip(usize::from(sp.marks)) {
            [m.reserve[0], m.reserve[1]] = line.to_le_bytes();
        }
        if sp.bare && self.open_marks() == 0 {
            self.truncate(sp.head as usize);
        }
    }

    /// Undoes back to savepoint `sp` (03 "Savepoints"): restores every
    /// record pushed since it through `target`, newest first, truncates the
    /// buffer to it and releases it; marks opened since it are closed (their
    /// records were restored with the rest), older marks are untouched. Keep
    /// records since it are dropped, not re-emitted: the batch they came in is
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
        self.set_cursor(OPEN_AT, keep as u8);
        self.release(sp);
        Ok(())
    }
}
