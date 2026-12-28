//! The mark buffer as `emit` sees it (#437 moved it out of `journal.rs`,
//! which is past its file-size line): one trait over the four-seat and the
//! eight-seat buffer, so a fold takes either.

use super::*;
use crate::event::EventKind;

/// A mark buffer of any length, as `emit` sees it: the four-seat and the
/// eight-seat stores hold buffers of different lengths, each sized from its
/// own worst case (01 "Bookkeeping worst cases"), and `emit`'s regions take
/// either. Each method is [`MarkBuffer`]'s method of the same name.
pub trait MarkOps: Copy {
    /// [`MarkBuffer::head`].
    fn head(&self) -> usize;
    /// [`MarkBuffer::free`].
    fn free(&self) -> usize;
    /// [`MarkBuffer::open_marks`].
    fn open_marks(&self) -> usize;
    /// [`MarkBuffer::newest`].
    fn newest(&self) -> Option<MarkHandle>;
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
    /// [`MarkBuffer::push_data`]: a record whose region the caller checked.
    fn push_data(&mut self, rec: UndoRec, prior: &[u8]) -> Result<bool, CapacityExceeded>;
    /// [`MarkBuffer::push_image`].
    fn push_image<const N: usize>(
        &mut self,
        rec: UndoRec,
        prior: &[u8; N],
    ) -> Result<bool, CapacityExceeded>;
    /// [`MarkBuffer::push_keep`].
    fn push_keep(&mut self, event: u16, events: &[Event]) -> Result<bool, CapacityExceeded>;
    /// [`MarkBuffer::push_keep_of`].
    fn push_keep_of(
        &mut self,
        owner: MarkHandle,
        event: u16,
        events: &[Event],
    ) -> Result<bool, CapacityExceeded>;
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
    /// [`MarkBuffer::word_at_mark`].
    fn word_at_mark(&self, h: MarkHandle, pool_id: u16, word: usize) -> Option<u32>;
    /// [`MarkBuffer::keeps_kind`].
    fn keeps_kind(&self, h: MarkHandle, kind: EventKind) -> bool;
    /// [`MarkBuffer::truncate_to`].
    fn truncate_to(&mut self, head: usize);
    /// [`MarkBuffer::close`].
    fn close(&mut self, h: MarkHandle) -> Result<(), MarkError>;
    /// [`MarkBuffer::open_caller`].
    fn open_caller(&mut self, state: MarkState) -> Result<MarkHandle, CapacityExceeded>;
    /// [`MarkBuffer::has_caller_above`].
    fn has_caller_above(&self, h: MarkHandle) -> bool;
    /// [`MarkBuffer::close_game`].
    fn close_game(&mut self, h: MarkHandle) -> Result<(), MarkError>;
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
    #[inline(always)]
    fn head(&self) -> usize {
        Self::head(self)
    }
    #[inline(always)]
    fn free(&self) -> usize {
        Self::free(self)
    }
    #[inline(always)]
    fn open_marks(&self) -> usize {
        Self::open_marks(self)
    }
    #[inline(always)]
    fn newest(&self) -> Option<MarkHandle> {
        Self::newest(self)
    }
    #[inline(always)]
    fn is_open(&self) -> bool {
        Self::is_open(self)
    }
    #[inline(always)]
    fn save_used(&self) -> usize {
        Self::save_used(self)
    }
    #[inline]
    fn savepoint(&mut self, used: u16) -> Option<Savepoint> {
        Self::savepoint(self, used)
    }
    #[inline]
    fn release(&mut self, sp: Savepoint) {
        Self::release(self, sp);
    }
    #[inline]
    fn bare(&mut self, used: u16) -> Savepoint {
        Self::bare(self, used)
    }
    #[inline]
    fn rollback_to<T: UndoTarget>(
        &mut self,
        sp: Savepoint,
        target: &mut T,
    ) -> Result<(), MarkError> {
        Self::rollback_to(self, sp, target)
    }
    #[inline(always)]
    fn mark(&self, index: usize) -> Option<&Mark> {
        Self::mark(self, index)
    }
    #[inline]
    fn open(&mut self, state: MarkState) -> Result<MarkHandle, CapacityExceeded> {
        Self::open(self, state)
    }
    fn push(&mut self, rec: UndoRec, prior: &[u8]) -> Result<bool, CapacityExceeded> {
        Self::push(self, rec, prior)
    }
    #[inline(always)]
    fn push_data(&mut self, rec: UndoRec, prior: &[u8]) -> Result<bool, CapacityExceeded> {
        Self::push_data(self, rec, prior)
    }
    #[inline(always)]
    fn push_image<const N: usize>(
        &mut self,
        rec: UndoRec,
        prior: &[u8; N],
    ) -> Result<bool, CapacityExceeded> {
        Self::push_image(self, rec, prior)
    }
    fn push_keep(&mut self, event: u16, events: &[Event]) -> Result<bool, CapacityExceeded> {
        Self::push_keep(self, event, events)
    }
    fn push_keep_of(
        &mut self,
        owner: MarkHandle,
        event: u16,
        events: &[Event],
    ) -> Result<bool, CapacityExceeded> {
        Self::push_keep_of(self, owner, event, events)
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
    fn word_at_mark(&self, h: MarkHandle, pool_id: u16, word: usize) -> Option<u32> {
        Self::word_at_mark(self, h, pool_id, word)
    }
    fn keeps_kind(&self, h: MarkHandle, kind: EventKind) -> bool {
        Self::keeps_kind(self, h, kind)
    }
    #[cold]
    #[inline(never)]
    fn truncate_to(&mut self, head: usize) {
        Self::truncate_to(self, head);
    }
    fn close(&mut self, h: MarkHandle) -> Result<(), MarkError> {
        Self::close(self, h)
    }
    fn open_caller(&mut self, state: MarkState) -> Result<MarkHandle, CapacityExceeded> {
        Self::open_caller(self, state)
    }
    fn has_caller_above(&self, h: MarkHandle) -> bool {
        Self::has_caller_above(self, h)
    }
    fn close_game(&mut self, h: MarkHandle) -> Result<(), MarkError> {
        Self::close_game(self, h)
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
