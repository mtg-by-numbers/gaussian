//! `gx-state::free_scan`: word-at-a-time free-bitmap scan for slot allocation.
//!
//! Design: [01-store-identity-zones.md](../../../docs/hld/01-store-identity-zones.md);
//! module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! A free bitmap sets bit `i` when slot `i` is free (`zone::bit(free, i)`).
//! Scanning one `u32` word at a time skips 32 occupied slots per iteration
//! instead of testing one bit at a time.

/// Returns the lowest bit index `i` with `from <= i < end` that is set in
/// `words`, scanning one `u32` word at a time.
///
/// `end` is clamped to `words.len() * 32`; returns `None` when `from >= end`
/// or no bit in `from..end` is set.
#[inline]
pub fn first_set_from(words: &[u32], from: usize, end: usize) -> Option<usize> {
    let limit = end.min(words.len().saturating_mul(32));
    if from >= limit {
        return None;
    }
    let first_word = from / 32;
    let last_word = (limit - 1) / 32;
    let tail = words.get(first_word..=last_word)?;
    let mut iter = tail.iter().enumerate();
    if let Some((_, &w0)) = iter.next() {
        let masked = w0 & (u32::MAX << (from & 31));
        if masked != 0 {
            let idx = first_word * 32 + masked.trailing_zeros() as usize;
            return (idx < limit).then_some(idx);
        }
    }
    for (offset, &w) in iter {
        if w != 0 {
            let idx = (first_word + offset) * 32 + w.trailing_zeros() as usize;
            return (idx < limit).then_some(idx);
        }
    }
    None
}
