//! `trig_index`'s E-bit set rows: little-endian bytes read a word at a
//! time (08 "Data"; audit row C8).

use super::{Bits, EMPTY};

/// The set held by the little-endian bytes `src`: eight bytes make one
/// word; a short tail is zero-filled and bytes past [`Bits`] are ignored.
pub fn set_from_bytes(src: &[u8]) -> Bits {
    let mut b = EMPTY;
    let (words, tail) = src.as_chunks::<8>();
    for (w, x) in b.iter_mut().zip(words) {
        *w = u64::from_le_bytes(*x);
    }
    if !tail.is_empty()
        && let Some(w) = b.get_mut(words.len())
    {
        let mut pad = [0u8; 8];
        for (p, x) in pad.iter_mut().zip(tail) {
            *p = *x;
        }
        *w = u64::from_le_bytes(pad);
    }
    b
}
