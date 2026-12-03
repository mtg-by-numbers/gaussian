//! The mark buffer's blob form (12 "Decisions": L1 contents; D10).
//!
//! Design: [12-state-blob.md](../../../../docs/hld/12-state-blob.md) and
//! [03-events-journal.md](../../../../docs/hld/03-events-journal.md).
//!
//! An L1 blob taken while an undo mark is open carries the buffer's cursor,
//! its records up to `head` and the four marks; every byte past `head` and
//! every mark past `open` is zero by the buffer's own invariant, so nothing
//! else is sent. [`MarkBuffer::check_wire`] validates a candidate before
//! [`MarkBuffer::load`] writes it, so a bad blob leaves the store as it was.

use super::{
    BARE_AT, CURSOR_BYTES, KEEP_BYTES, MAX_MARKS, Mark, MarkBuffer, OPEN_AT, SAVE_USED_AT, UndoRec,
    pad8, region,
};

/// Why a mark buffer's blob form was refused.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WireError {
    /// Shorter than the cursor, or longer than the buffer.
    Length(usize),
    /// The cursor's `head` is not the records' length.
    Head(u32),
    /// No mark open, or more than four.
    Open(u8),
    /// A savepoint is open: never so at a decision (03 "Savepoints").
    Savepoint,
    /// Mark `i` is past `head`, before the mark below it, or a mark past
    /// `open` is not zero.
    Mark(usize),
    /// The record at this offset is malformed.
    Record(u32),
}

/// Size of the record at `at` in `rec[..end]`, as `MarkBuffer::record_size`.
fn size_at(rec: &[u8], at: usize) -> Option<usize> {
    let (reg, len) = match rec.get(at..at.checked_add(2)?) {
        Some(&[r, l]) => (r, usize::from(l)),
        _ => return None,
    };
    let body = if reg == region::KEEP {
        KEEP_BYTES * len
    } else {
        pad8(len)
    };
    let size = UndoRec::SIZE + body;
    (reg <= region::LAST && at + size <= rec.len()).then_some(size)
}

impl<const LEN: usize> MarkBuffer<LEN> {
    /// The cursor and the records in use: the bytes an L1 blob sends.
    pub fn used_bytes(&self) -> &[u8] {
        let end = CURSOR_BYTES.saturating_add(self.head()).min(LEN);
        self.bytes.get(..end).unwrap_or(&[])
    }

    /// The four marks, open ones first.
    pub fn marks(&self) -> &[Mark; MAX_MARKS] {
        &self.marks
    }

    /// Checks a blob's cursor-and-records `used` and `marks` as a buffer at a
    /// decision: at least one mark open, no savepoint, `head` equal to the
    /// records sent, marks in buffer order within them, every record whole.
    pub fn check_wire(used: &[u8], marks: &[Mark; MAX_MARKS]) -> Result<(), WireError> {
        if used.len() < CURSOR_BYTES || used.len() > LEN {
            return Err(WireError::Length(used.len()));
        }
        let (cur, rec) = used
            .split_at_checked(CURSOR_BYTES)
            .ok_or(WireError::Length(used.len()))?;
        let cur = <[u8; CURSOR_BYTES]>::try_from(cur).map_err(|_| WireError::Length(used.len()))?;
        let head = u32::from_le_bytes([cur[0], cur[1], cur[2], cur[3]]);
        if head as usize != rec.len() {
            return Err(WireError::Head(head));
        }
        let open = cur[OPEN_AT];
        if open == 0 || usize::from(open) > MAX_MARKS {
            return Err(WireError::Open(open));
        }
        if cur[SAVE_USED_AT] | cur[SAVE_USED_AT + 1] | cur[BARE_AT] != 0 {
            return Err(WireError::Savepoint);
        }
        let mut floor = 0u32;
        for (i, m) in marks.iter().enumerate() {
            let [_, _, r2, r3, r4, r5] = m.reserve;
            let bad = if i < usize::from(open) {
                m.buffer_at < floor || m.buffer_at > head || [r2, r3, r4, r5] != [0; 4]
            } else {
                *m != Mark::ZERO
            };
            if bad {
                return Err(WireError::Mark(i));
            }
            floor = floor.max(m.buffer_at);
        }
        let mut at = 0usize;
        while at < rec.len() {
            at += size_at(rec, at).ok_or(WireError::Record(at as u32))?;
        }
        Ok(())
    }

    /// Writes a checked blob form over this buffer; every byte past `head`
    /// and every mark past `open` is zero after, as the buffer's invariant
    /// says. Refuses what [`Self::check_wire`] refuses, writing nothing.
    pub fn load(&mut self, used: &[u8], marks: &[Mark; MAX_MARKS]) -> Result<(), WireError> {
        Self::check_wire(used, marks)?;
        let (dst, rest) = self
            .bytes
            .split_at_mut_checked(used.len())
            .ok_or(WireError::Length(used.len()))?;
        dst.copy_from_slice(used);
        rest.fill(0);
        self.marks = *marks;
        Ok(())
    }
}
