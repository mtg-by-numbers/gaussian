//! The record pushes: one record's header, its prior bytes and its pad (03
//! "Undo marks"). A child module of `journal` only so that file stays
//! within its size cap; nothing here is public beyond `journal`'s own API.
//!
//! Design: [03-events-journal.md](../../../../docs/hld/03-events-journal.md).

use super::*;

/// Packs a 1..=8 byte slice into a zero-padded 8-byte word without calling
/// `memcpy` for the common 1/2/3/4/8-byte field saves.
#[inline(always)]
fn pack_small(prior: &[u8]) -> [u8; 8] {
    match *prior {
        [a] => [a, 0, 0, 0, 0, 0, 0, 0],
        [a, b] => [a, b, 0, 0, 0, 0, 0, 0],
        [a, b, c] => [a, b, c, 0, 0, 0, 0, 0],
        [a, b, c, d] => [a, b, c, d, 0, 0, 0, 0],
        [a, b, c, d, e, f, g, h] => [a, b, c, d, e, f, g, h],
        _ => {
            let mut w = [0u8; 8];
            for (dst, &src) in w.iter_mut().zip(prior) {
                *dst = src;
            }
            w
        }
    }
}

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
    #[inline(always)]
    pub fn push_data(&mut self, rec: UndoRec, prior: &[u8]) -> Result<bool, CapacityExceeded> {
        if !self.is_open() {
            return Ok(false);
        }
        let plen = prior.len();
        let (t, o, e) = (
            rec.target.to_le_bytes(),
            rec.offset.to_le_bytes(),
            rec.event.to_le_bytes(),
        );
        let hd = [rec.region, plen as u8, t[0], t[1], o[0], o[1], e[0], e[1]];
        if (1..=8).contains(&plen) {
            const TOTAL: usize = UndoRec::SIZE + 8;
            let at = self.head();
            let free = Self::CAPACITY - at;
            if TOTAL > free {
                return Err(CapacityExceeded {
                    what: Capacity::Undo,
                    need: TOTAL as u32,
                    free: free as u32,
                });
            }
            let word = pack_small(prior);
            if let Some(dst) = self
                .bytes
                .get_mut(CURSOR_BYTES + at..CURSOR_BYTES + at + TOTAL)
                && let Some((h, body)) = dst.split_first_chunk_mut::<{ UndoRec::SIZE }>()
                && let Some((b, _)) = body.split_first_chunk_mut::<8>()
            {
                *h = hd;
                *b = word;
            }
            self.set_head(at + TOTAL);
            return Ok(true);
        }
        self.push_data_large(hd, prior)
    }

    /// Out-of-line push for prior slices over 8 bytes, keeping the hot
    /// `<= 8`-byte path free of variable-length `memcpy` and padding logic.
    #[inline(never)]
    fn push_data_large(
        &mut self,
        hd: [u8; UndoRec::SIZE],
        prior: &[u8],
    ) -> Result<bool, CapacityExceeded> {
        let plen = prior.len();
        if plen > MAX_PRIOR {
            return Err(CapacityExceeded::record(plen));
        }
        let padded = pad8(plen);
        let total = UndoRec::SIZE + padded;
        let at = self.head();
        let free = Self::CAPACITY - at;
        if total > free {
            return Err(CapacityExceeded {
                what: Capacity::Undo,
                need: total as u32,
                free: free as u32,
            });
        }
        if let Some(dst) = self
            .bytes
            .get_mut(CURSOR_BYTES + at..CURSOR_BYTES + at + total)
            && let Some((h, body)) = dst.split_first_chunk_mut::<{ UndoRec::SIZE }>()
        {
            *h = hd;
            if !plen.is_multiple_of(8)
                && let Some(tail) = body.get_mut(padded - 8..padded)
            {
                tail.copy_from_slice(&[0; 8]);
            }
            if let Some(p) = body.get_mut(..plen) {
                p.copy_from_slice(prior);
            }
        }
        self.set_head(at + total);
        Ok(true)
    }
}
