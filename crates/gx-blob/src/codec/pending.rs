//! `gx-blob::codec::pending`: sparse wire encoding and validation of
//! `store.pending` and `store.pending_free` (#7557 part 1; 12 "Algorithms").
//!
//! Wire payload of the `pending` section: the `pending_free` words (little-endian
//! `u32`, padding bits past the last row written as zero), followed by only the
//! live `Pending` rows in ascending row order. Row count and row numbers follow
//! from the mask, keeping the full-table bound below the prior fixed layout.

use super::{CodecError, Get, Invalid, Put, Reader, Section, Writer};
use crate::schema::d12_state_blob::BlobHeader;
use crate::schema::{self, Wire};
use gx_state::store::d08_triggers::Pending;

/// Valid-row bitmask for word `wi` of a `rows`-row pool (bits `>= rows` are 0).
#[inline]
const fn valid_bits(wi: usize, rows: usize) -> u32 {
    let base = 32 * wi;
    if base >= rows {
        0
    } else if rows - base >= 32 {
        u32::MAX
    } else {
        (1u32 << (rows - base)) - 1
    }
}

/// Number of live rows in `pending_free` below `len` (reads only the mask words).
pub(crate) fn used_pending_count(free: &[u32], len: usize) -> usize {
    let mut n = 0usize;
    for (wi, &word) in free.iter().enumerate() {
        let valid = valid_bits(wi, len);
        if valid == 0 {
            break;
        }
        n += ((!word) & valid).count_ones() as usize;
    }
    n
}

/// The pending table and its free mask, written as the free-mask words (padding
/// bits zero) followed by each live `Pending` row in ascending row order.
pub struct SparsePending<'a, const K: usize, const W: usize>(
    pub &'a [Pending; K],
    pub &'a [u32; W],
);

impl<const K: usize, const W: usize> Put for SparsePending<'_, K, W> {
    fn put_len(&self, _default: usize) -> usize {
        4 * W + used_pending_count(self.1, K) * Pending::SIZE
    }

    fn put_dyn(&self, w: &mut Writer<'_>) -> Result<(), CodecError> {
        for (wi, &word) in self.1.iter().enumerate() {
            let clean = word & valid_bits(wi, K);
            w.bytes(&clean.to_le_bytes())?;
        }
        for (wi, &word) in self.1.iter().enumerate() {
            let mut m = (!word) & valid_bits(wi, K);
            while m != 0 {
                let row = 32 * wi + m.trailing_zeros() as usize;
                m &= m - 1;
                if let Some(p) = <[Pending]>::get(self.0, row) {
                    p.put(w)?;
                }
            }
        }
        Ok(())
    }
}

/// Mutable pending table and free mask for sparse decoding.
pub struct SparsePendingMut<'a, const K: usize, const W: usize>(
    pub &'a mut [Pending; K],
    pub &'a mut [u32; W],
);

impl<const K: usize, const W: usize> Get for SparsePendingMut<'_, K, W> {
    fn get_dyn(&mut self, _bytes: usize, r: &mut Reader<'_>) -> Result<(), CodecError> {
        self.1.get(r)?;
        self.0.fill(Pending::ZERO);
        for (wi, &word) in self.1.iter().enumerate() {
            let mut m = (!word) & valid_bits(wi, K);
            while m != 0 {
                let row = 32 * wi + m.trailing_zeros() as usize;
                m &= m - 1;
                if let Some(dst) = <[Pending]>::get_mut(self.0, row) {
                    dst.get(r)?;
                }
            }
        }
        Ok(())
    }
}

/// Validates a sparse `pending` section payload before any store byte is written:
/// truncation, payload holds the free mask, every padding bit past the last row
/// is zero, and payload length equals `mask_bytes + used * Pending::SIZE`.
pub(crate) fn validate_pending(
    s: &Section,
    seats: u8,
    len: u32,
    r: &mut Reader<'_>,
) -> Result<(), CodecError> {
    let (rows, mask_bytes) = schema::pending_dims(seats);
    let payload = r.take(len as usize)?;
    let Some(mask) = payload.get(..mask_bytes) else {
        return Err(CodecError::Length {
            tag: s.tag,
            found: len,
            want: mask_bytes as u32,
        });
    };
    let mut used = 0usize;
    for (wi, w) in mask.as_chunks::<4>().0.iter().enumerate() {
        let word = u32::from_le_bytes(*w);
        let valid = valid_bits(wi, rows);
        if word & !valid != 0 {
            return Err(CodecError::Invalid(Invalid::PendingPad { word: wi as u8 }));
        }
        used += ((!word) & valid).count_ones() as usize;
    }
    let want = mask_bytes + used * Pending::SIZE;
    if len as usize != want {
        return Err(CodecError::Length {
            tag: s.tag,
            found: len,
            want: want as u32,
        });
    }
    Ok(())
}

/// Payload byte range `(start, end)` of section `name` in a checked blob,
/// walking each section's actual frame length.
pub(crate) fn section_range(
    blob: &[u8],
    sections: &[Section],
    name: &str,
) -> Option<(usize, usize)> {
    let mut at = BlobHeader::SIZE;
    for s in sections {
        let len_at = at + schema::frame::LEN;
        let b = blob.get(len_at..len_at + 4)?;
        let len = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
        let start = at + schema::frame::SIZE;
        let end = start.checked_add(len)?;
        if s.name == name {
            return (end <= blob.len()).then_some((start, end));
        }
        at = end;
    }
    None
}
