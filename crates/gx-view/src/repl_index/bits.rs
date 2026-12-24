//! `repl_index`'s E-bit sets: one bit per entry (07 "Data").

use super::{Bits, EMPTY, SET_BYTES};

/// Whether `b` holds entry `i`.
pub fn has(b: &Bits, i: usize) -> bool {
    b.get(i / 64).is_some_and(|w| w & (1 << (i % 64)) != 0)
}

/// Adds entry `i` to `b`.
pub fn insert(b: &mut Bits, i: usize) {
    if let Some(w) = b.get_mut(i / 64) {
        *w |= 1 << (i % 64);
    }
}

/// Removes entry `i` from `b`.
pub fn remove(b: &mut Bits, i: usize) {
    if let Some(w) = b.get_mut(i / 64) {
        *w &= !(1 << (i % 64));
    }
}

/// Whether `b` is empty.
pub fn is_empty(b: &Bits) -> bool {
    b.iter().all(|w| *w == 0)
}

/// Entries in `b`.
pub fn count(b: &Bits) -> u32 {
    b.iter().map(|w| w.count_ones()).sum()
}

/// The lowest entry in `b`.
pub fn first(b: &Bits) -> Option<usize> {
    b.iter()
        .enumerate()
        .find(|(_, w)| **w != 0)
        .map(|(i, w)| 64 * i + w.trailing_zeros() as usize)
}

/// `b` as `bytes` little-endian bytes (a frame's E-bit field).
pub fn to_bytes(b: &Bits, out: &mut [u8]) {
    let (words, rest) = out.as_chunks_mut::<8>();
    let full = words.len();
    let word = |i: usize| b.get(i).map_or([0; 8], |w| w.to_le_bytes());
    for (i, o) in words.iter_mut().enumerate() {
        *o = word(i);
    }
    for (o, x) in rest.iter_mut().zip(word(full)) {
        *o = x;
    }
}

/// The set from little-endian bytes.
pub fn from_bytes(src: &[u8]) -> Bits {
    let mut b = EMPTY;
    let (words, rest) = src.get(..SET_BYTES).unwrap_or(src).as_chunks::<8>();
    for (w, x) in b.iter_mut().zip(words) {
        *w = u64::from_le_bytes(*x);
    }
    if let Some(w) = b.get_mut(words.len()) {
        for (i, x) in rest.iter().enumerate() {
            *w |= u64::from(*x) << (8 * i);
        }
    }
    b
}
