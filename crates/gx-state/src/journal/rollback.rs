//! The undo-mark rollback, split out of `journal.rs` (the file-size rule):
//! validate and count the keep records, restore the prior bytes newest first,
//! re-emit the keeps (CR 734.1).
//!
//! Design: [03-events-journal.md](../../../../docs/hld/03-events-journal.md).

use super::{
    BARE_AT, Capacity, CapacityExceeded, Event, KEEP_BYTES, MAX_MARKS, Mark, MarkBuffer, MarkError,
    MarkHandle, MarkState, OPEN_AT, SAVE_USED_AT, UndoRec, UndoTarget, pad8, record_size_in,
    region,
};

impl<const LEN: usize> MarkBuffer<LEN> {
    /// Out-of-line non-data record handling (`KEEP`, `KEEP_DATA`, `FULL`) for
    /// [`Self::walk_counting`], keeping `keep_live` and its mark-slice setup
    /// off the hot data loop.
    #[cold]
    #[inline(never)]
    fn count_non_data(
        &self,
        i: usize,
        at: usize,
        (reg, len): (u8, u8),
        live: &mut bool,
        (nkeep, nwords): (&mut usize, &mut usize),
    ) -> usize {
        if reg == region::FULL {
            return UndoRec::SIZE + pad8(usize::from(len));
        }
        let hd = self.read_header(at);
        if reg == region::KEEP {
            *live = self.keep_live(&hd, i);
            if *live {
                *nkeep += usize::from(len);
            }
            UndoRec::SIZE + KEEP_BYTES * usize::from(len)
        } else {
            if *live {
                *nwords += usize::from(len) / 2;
            }
            UndoRec::SIZE + pad8(usize::from(len))
        }
    }

    /// One forward walk from `start` to `end` that validates every record
    /// (a malformed one fails), writes the offsets of the first `N` to
    /// `out` and counts, for a rollback to mark `i`, the live keep events and
    /// kept order words ([`Self::keep_live`]). Returns the records walked and
    /// the two counts. A header is decoded only for keep records; the data
    /// records are decoded once, by the restore.
    #[inline(always)]
    fn walk_counting<const N: usize>(
        &self,
        i: usize,
        start: usize,
        end: usize,
        out: &mut [u16; N],
    ) -> Result<(usize, usize, usize), MarkError> {
        let Some(rec) = self.rec().get(..end) else {
            return Err(MarkError::Corrupt(end as u32));
        };
        let (mut at, mut n, mut nkeep, mut nwords, mut live) =
            (start, 0usize, 0usize, 0usize, false);
        while at < rec.len() {
            if at + UndoRec::SIZE > rec.len() {
                return Err(MarkError::Corrupt(at as u32));
            }
            let Some(&[reg, len]) = rec.get(at..at + 2) else {
                return Err(MarkError::Corrupt(at as u32));
            };
            if reg > region::LAST {
                return Err(MarkError::Corrupt(at as u32));
            }
            let size = if region::is_data(reg) {
                UndoRec::SIZE + pad8(usize::from(len))
            } else {
                self.count_non_data(i, at, (reg, len), &mut live, (&mut nkeep, &mut nwords))
            };
            if at + size > rec.len() {
                return Err(MarkError::Corrupt(at as u32));
            }
            if let Some(x) = out.get_mut(n) {
                *x = ((at - start) >> 3) as u16;
            }
            n += 1;
            at += size;
        }
        Ok((n, nkeep, nwords))
    }

    /// Copies the live keep events, oldest first, to `keeps` and their kept
    /// orders to `words` ([`Self::count_keeps`] sized both).
    #[cold]
    #[inline(never)]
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

    /// Word `word` of pool `pool_id` ([`super::pool`]) as it was when mark `h`
    /// opened: the bytes of its first record since. `None` when nothing wrote it
    /// under the mark, so that it still reads as it did, or when `h` is not open.
    /// Reads only; the rollback would restore the same bytes.
    #[cold]
    pub fn word_at_mark(&self, h: MarkHandle, pool_id: u16, word: usize) -> Option<u32> {
        let i = self.resolve(h).ok()?;
        let (mut at, end) = (self.marks.get(i)?.buffer_at as usize, self.head());
        while at < end {
            let size = self.record_size(at, end)?;
            let hd = self.read_header(at);
            if hd.region == region::POOLS
                && hd.target == pool_id
                && usize::from(hd.offset) == 4 * word
            {
                let body = self.rec().get(at + UndoRec::SIZE..)?;
                return body.first_chunk::<4>().map(|b| u32::from_le_bytes(*b));
            }
            at += size;
        }
        None
    }

    /// Whether a rollback to mark `h` would bring an event of `kind` back ([`Self::copy_keeps`]).
    /// Reads only; `false` when `h` is not open.
    #[cold]
    pub fn keeps_kind(&self, h: MarkHandle, kind: crate::event::EventKind) -> bool {
        let Ok(i) = self.resolve(h) else {
            return false;
        };
        let (mut at, end) = (
            self.marks.get(i).map_or(0, |m| m.buffer_at as usize),
            self.head(),
        );
        while at < end {
            let Some(size) = self.record_size(at, end) else {
                return false;
            };
            let hd = self.read_header(at);
            if hd.region == region::KEEP && self.keep_live(&hd, i) {
                let body = self.rec().get(at + UndoRec::SIZE..).unwrap_or(&[]);
                let rows = body.as_chunks::<KEEP_BYTES>().0.iter();
                if (rows.take(hd.len as usize)).any(|r| kept_row(r).event_kind() == Some(kind)) {
                    return true;
                }
            }
            at += size;
        }
        false
    }

    /// Whether keep record `hd` comes back from a rollback to mark `i`: its
    /// owner (the mark newest when it was pushed) is mark `i` or a newer
    /// open one. A closed mark's keeps were committed with it, so an
    /// enclosing mark rolls back to exactly its own start (D6).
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
        let mark = *self.marks.get(i).ok_or(MarkError::NoMark)?;
        let start = mark.buffer_at as usize;
        let end = self.head();
        let span = end.saturating_sub(start);

        let nkeep = if start == end {
            0
        } else if span <= SEG_SMALL * 16 {
            self.rollback_walk::<SEG_SMALL, T>(i, start, end, target, keeps, words)?
        } else if span <= SEG_MED * 16 {
            self.rollback_walk_sized::<SEG_MED, T>(i, start, end, target, keeps, words)?
        } else if span <= SEG_1K * 16 {
            self.rollback_walk_sized::<SEG_1K, T>(i, start, end, target, keeps, words)?
        } else {
            self.rollback_walk_sized::<SEG_LARGE, T>(i, start, end, target, keeps, words)?
        };

        // Nothing left to own the buffer (the outermost mark, no bare savepoint):
        // empty it, bytes a released bare savepoint left below `start` too (#1627).
        let owned = (i as u8 | self.bytes.get(BARE_AT).copied().unwrap_or(0)) != 0;
        self.truncate(start * usize::from(owned));
        let saved = u16::from_le_bytes([mark.reserve[0], mark.reserve[1]]);
        let state = MarkState::of(&mark);
        for m in self.marks.iter_mut().skip(i) {
            *m = Mark::ZERO;
        }
        self.set_cursor(OPEN_AT, i as u8);
        let line = if owned { saved } else { 0 };
        if let Some(d) = self.bytes.get_mut(SAVE_USED_AT..SAVE_USED_AT + 2) {
            d.copy_from_slice(&line.to_le_bytes());
        }
        Ok((state, nkeep))
    }

    /// Out-of-line larger-span rollback so small rollbacks do not reserve the
    /// larger offset buffers on the stack.
    #[inline(never)]
    fn rollback_walk_sized<const N: usize, T: UndoTarget>(
        &self,
        i: usize,
        start: usize,
        end: usize,
        target: &mut T,
        keeps: &mut [Event],
        words: &mut [u16],
    ) -> Result<usize, MarkError> {
        self.rollback_walk::<N, T>(i, start, end, target, keeps, words)
    }

    #[inline(always)]
    fn rollback_walk<const N: usize, T: UndoTarget>(
        &self,
        i: usize,
        start: usize,
        end: usize,
        target: &mut T,
        keeps: &mut [Event],
        words: &mut [u16],
    ) -> Result<usize, MarkError> {
        // One validating walk: record offsets (in 8-byte units from `start`) and
        // the live keep counts.
        let mut seg = [0u16; N];
        let (n, nkeep, nwords) = self.walk_counting(i, start, end, &mut seg)?;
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
        self.restore_walked(start, end, n, &mut seg, target)?;
        // Keep events, oldest first; most rollbacks have none.
        if nkeep | nwords != 0 {
            self.copy_keeps(i, start, end, keeps, words)?;
        }
        Ok(nkeep)
    }

    /// Restores the prior bytes of every record from `start` to `end` through
    /// `target`, newest first; keep, keep-data and `Full` records restore
    /// nothing. Linear in the records: one forward walk validates every
    /// record before any byte is restored and keeps the first `SEG_SMALL` /
    /// [`SEG`] / `SEG_LARGE` record offsets, covering every typical search
    /// rollout in one walk. A longer range takes checkpoints every `stride`
    /// records (at most [`SEG`] of them), then walks each segment forward once
    /// and restores it backward. No allocation.
    #[inline(always)]
    pub(super) fn restore_range<T: UndoTarget>(
        &self,
        start: usize,
        end: usize,
        target: &mut T,
    ) -> Result<(), MarkError> {
        let span = end.saturating_sub(start);
        if span <= SEG_SMALL * 16 {
            let mut seg = [0u16; SEG_SMALL];
            let n = self.walk_one(start, end, usize::MAX, &mut seg)?;
            self.restore_walked(start, end, n, &mut seg, target)
        } else if span <= SEG_MED * 16 {
            self.restore_range_sized::<SEG_MED, T>(start, end, target)
        } else if span <= SEG_1K * 16 {
            self.restore_range_sized::<SEG_1K, T>(start, end, target)
        } else {
            self.restore_range_sized::<SEG_LARGE, T>(start, end, target)
        }
    }

    #[inline(never)]
    fn restore_range_sized<const N: usize, T: UndoTarget>(
        &self,
        start: usize,
        end: usize,
        target: &mut T,
    ) -> Result<(), MarkError> {
        let mut seg = [0u16; N];
        let n = self.walk_one(start, end, usize::MAX, &mut seg)?;
        self.restore_walked(start, end, n, &mut seg, target)
    }

    /// [`Self::restore_range`] after a forward walk of `n` records from
    /// `start` has validated them and left the first `seg.len()` relative
    /// 8-byte offsets in `seg`.
    #[inline(always)]
    fn restore_walked<T: UndoTarget>(
        &self,
        start: usize,
        end: usize,
        n: usize,
        seg: &mut [u16],
        target: &mut T,
    ) -> Result<(), MarkError> {
        if n <= seg.len() {
            return self.restore_seg(start, seg.get(..n).unwrap_or(&[]), target);
        }
        self.restore_chunked(start, end, n, seg, target)
    }

    /// Checkpoint fallback for ranges with more records than `seg.len()`.
    #[cold]
    #[inline(never)]
    fn restore_chunked<T: UndoTarget>(
        &self,
        start: usize,
        end: usize,
        n: usize,
        seg: &mut [u16],
        target: &mut T,
    ) -> Result<(), MarkError> {
        let cap = seg.len().max(SEG);
        let mut extra = [0u16; SEG];
        let buf: &mut [u16] = if seg.len() >= SEG { seg } else { &mut extra };
        let stride = n.div_ceil(SEG);
        let mut checks = [0u32; SEG];
        self.walk_stride(start, end, stride, &mut checks)?;
        for c in (0..n.div_ceil(stride)).rev() {
            let from = checks.get(c).copied().unwrap_or(0) as usize;
            let k = self.walk_one(from, end, stride, buf)?;
            self.restore_seg(from, buf.get(..k.min(cap)).unwrap_or(&[]), target)?;
        }
        Ok(())
    }

    /// Walks at most `max` records forward from `start` to `end`, writing
    /// every relative 8-byte offset `((at - start) >> 3)` to `out` while it
    /// has room; returns the records walked.
    fn walk_one(
        &self,
        start: usize,
        end: usize,
        max: usize,
        out: &mut [u16],
    ) -> Result<usize, MarkError> {
        let rec = self.rec();
        let (mut at, mut n) = (start, 0usize);
        while at < end && n < max {
            if let Some(x) = out.get_mut(n) {
                *x = ((at - start) >> 3) as u16;
            }
            n += 1;
            at += record_size_in(rec, at, end).ok_or(MarkError::Corrupt(at as u32))?;
        }
        Ok(n)
    }

    /// Walks forward from `at` to `end`, writing the offset of every
    /// `every`-th record to `out` while it has room (no division per record).
    fn walk_stride(
        &self,
        mut at: usize,
        end: usize,
        every: usize,
        out: &mut [u32],
    ) -> Result<usize, MarkError> {
        let rec = self.rec();
        let (mut n, mut rem, mut out_i) = (0usize, 0usize, 0usize);
        while at < end {
            if rem == 0 {
                if let Some(x) = out.get_mut(out_i) {
                    *x = at as u32;
                    out_i += 1;
                }
                rem = every;
            }
            rem -= 1;
            n += 1;
            at += record_size_in(rec, at, end).ok_or(MarkError::Corrupt(at as u32))?;
        }
        Ok(n)
    }

    /// Restores the records at relative 8-byte offsets `offs` from `start`,
    /// last first: one header read and one prior-byte slice per record. Kept
    /// out of line so its loop stays free of `rollback_kept`'s caller-saved
    /// reloads across `target.restore`.
    #[inline(never)]
    fn restore_seg<T: UndoTarget>(
        &self,
        start: usize,
        offs: &[u16],
        target: &mut T,
    ) -> Result<(), MarkError> {
        let rec = self.rec();
        for &o in offs.iter().rev() {
            let off = start + (usize::from(o) << 3);
            let Some((&[reg, len, t0, t1, o0, o1, e0, e1], body)) = rec
                .get(off..)
                .and_then(|s| s.split_first_chunk::<{ UndoRec::SIZE }>())
            else {
                return Err(MarkError::Target(off as u32));
            };
            if !region::is_data(reg) {
                continue;
            }
            let hd = UndoRec {
                region: reg,
                len,
                target: u16::from_le_bytes([t0, t1]),
                offset: u16::from_le_bytes([o0, o1]),
                event: u16::from_le_bytes([e0, e1]),
            };
            let prior = body.get(..usize::from(len));
            if !prior.is_some_and(|b| target.restore(&hd, b)) {
                return Err(MarkError::Target(off as u32));
            }
        }
        Ok(())
    }
}

/// Record offsets one rollback segment holds; a buffer holds at most
/// `SEG x SEG` records, so at most `SEG` checkpoints cover any range.
pub(super) const SEG: usize = 128;
// Relative 8-byte record offsets always fit in `u16`: `MarkBuffer::VALID`
// bounds `CAPACITY / 8 <= SEG * SEG`.
const _: () = assert!(SEG * SEG <= u16::MAX as usize);
/// Small stack offset buffer for single-decision rollbacks (`<= 1 KiB` span).
const SEG_SMALL: usize = 64;
/// Medium stack offset buffer for short multi-step rollbacks (`<= 4 KiB` span).
const SEG_MED: usize = 256;
/// 1K-class offset buffer for mid-depth rollouts (`<= 16,000 B` span; `2,000 B`
/// of `[u16; 1000]` stays compact on stack and under 2 KiB).
const SEG_1K: usize = 1000;
/// Large stack offset buffer for deep search rollouts (`<= 2048` records in one walk).
const SEG_LARGE: usize = 2048;

/// A keep record's row. A kept shuffle's order offset is rewritten by its
/// first data record; an empty library's has none, so it reads 0.
fn kept_row(row: &[u8; KEEP_BYTES]) -> Event {
    let ev = Event::from_bytes(row);
    if ev.event_kind() == Some(crate::event::EventKind::Shuffle) {
        ev.with_c(0)
    } else {
        ev
    }
}
