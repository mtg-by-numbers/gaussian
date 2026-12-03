//! The record pushes: one record's header, its prior bytes and its pad (03
//! "Undo marks"). A child module of `journal` only so that file stays
//! within its size cap; nothing here is public beyond `journal`'s own API.
//!
//! Design: [03-events-journal.md](../../../../docs/hld/03-events-journal.md).

use super::*;

impl<const LEN: usize> MarkBuffer<LEN> {
    /// Pushes one record: `rec`'s region, target, offset and event index, and
    /// the `prior` bytes the write is about to replace (`len` is set from it;
    /// storage is padded to 8 with zeros). Ok(false) when no mark is open:
    /// nothing needs keeping. Overflow changes nothing.
    pub fn push(&mut self, rec: UndoRec, prior: &[u8]) -> Result<bool, CapacityExceeded> {
        if !self.is_open() {
            return Ok(false);
        }
        if !region::is_data(rec.region) || rec.region > region::LAST {
            return Err(CapacityExceeded::record(prior.len()));
        }
        self.push_data(rec, prior)
    }

    /// [`MarkBuffer::push`] for a region the caller has checked (every
    /// [`MarkOps`] folder's `save` names its region as a constant, and
    /// `region::is_data` holds for all of them): the region test is the
    /// caller's, so this path is a length test and a copy.
    #[inline]
    pub fn push_data(&mut self, rec: UndoRec, prior: &[u8]) -> Result<bool, CapacityExceeded> {
        if !self.is_open() {
            return Ok(false);
        }
        if prior.len() > MAX_PRIOR {
            return Err(CapacityExceeded::record(prior.len()));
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
        // Both spans were reserved above, so neither `get_mut` is refused;
        // an indexing write here would be a panic lint in this crate.
        // The pad is zeroed (one 8-byte store under the record's last word):
        // a live record holds no byte a fork left behind.
        if (end > p)
            && let Some(d) = self.rec_mut().get_mut(end - 8..end)
        {
            d.copy_from_slice(&[0; 8]);
        }
        if let Some(d) = self.rec_mut().get_mut(p..p + prior.len()) {
            d.copy_from_slice(prior);
        }
        self.set_head(at + UndoRec::SIZE + pad8(prior.len()));
        Ok(true)
    }
}
