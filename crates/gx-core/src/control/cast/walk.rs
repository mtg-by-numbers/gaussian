//! The slot walk of a cast listing.

use gx_state::event::EmitStore;
use gx_state::zone;

use super::super::activate::SLOT_WORDS;

/// Inline ascending buffer size before spilling to the full slot bitmap.
/// Hands, commanders, and adventures fit here on the hot path so `empty()`
/// writes a single tag byte instead of zeroing 160 bytes of bitmap.
const SMALL: usize = 16;

/// Maximum slot index representable by the bitmap.
const MAX_SLOT: usize = 32 * SLOT_WORDS;

enum Inner {
    Empty,
    Small {
        slots: [u16; SMALL],
        len: u8,
        cur: u8,
    },
    Bits {
        words: [u32; SLOT_WORDS],
        lo: u8,
        hi: u8,
    },
}

/// The slots a listing visits, taken back least first (B-F17, B-F52): starts
/// empty (1 tag byte), holds up to [`SMALL`] distinct ascending slots inline,
/// and spills to a bitset over the largest layout's slots on overflow.
pub(in crate::control) struct SlotWalk {
    inner: Inner,
}

impl SlotWalk {
    /// An empty walk.
    #[inline(always)]
    pub(in crate::control) const fn empty() -> Self {
        Self {
            inner: Inner::Empty,
        }
    }

    /// Whether no slots remain to be popped.
    #[inline(always)]
    pub(in crate::control) fn is_empty(&self) -> bool {
        match &self.inner {
            Inner::Empty => true,
            Inner::Small { len, cur, .. } => *cur >= *len,
            Inner::Bits { words, lo, hi } => {
                let (lo, hi) = (usize::from(*lo), usize::from(*hi));
                words.get(lo..hi).is_none_or(|s| s.iter().all(|&w| w == 0))
            }
        }
    }

    /// `seat`'s hand, in one pass over its segment.
    #[inline]
    pub(in crate::control) fn hand<G: EmitStore>(g: &mut G, seat: u8) -> Self {
        let mut w = Self::empty();
        w.add_hand(g, seat);
        w
    }

    /// Adds `seat`'s hand, in one pass over its segment: [`hand`](Self::hand)
    /// for a walk already in place, so no copy of it is made.
    #[inline]
    pub(in crate::control) fn add_hand<G: EmitStore>(&mut self, g: &mut G, seat: u8) {
        let r = g.regions();
        let seg = zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat)));
        if seg.is_empty() {
            return;
        }
        if matches!(self.inner, Inner::Empty) && seg.len() <= SMALL {
            self.init_unique_small(seg);
            return;
        }
        for &s in seg {
            self.insert(s);
        }
    }

    /// Initializes an empty walk from a slice of distinct slots (`seg.len() <= SMALL`)
    /// with inline insertion sort, avoiding per-slot enum dispatch and `memmove`.
    #[inline(always)]
    fn init_unique_small(&mut self, seg: &[u16]) {
        let mut slots = [0u16; SMALL];
        let mut n = 0usize;
        for &s in seg {
            if usize::from(s) >= MAX_SLOT {
                continue;
            }
            let mut j = n;
            while j > 0 {
                let prev = slots.get(j - 1).copied().unwrap_or(0);
                if prev < s {
                    break;
                }
                if let Some(dst) = slots.get_mut(j) {
                    *dst = prev;
                }
                j -= 1;
            }
            if let Some(dst) = slots.get_mut(j) {
                *dst = s;
            }
            n += 1;
        }
        if n > 0 {
            self.inner = Inner::Small {
                slots,
                len: n as u8,
                cur: 0,
            };
        }
    }

    /// Adds `slot`.
    #[inline]
    pub(in crate::control) fn insert(&mut self, slot: u16) {
        if usize::from(slot) >= MAX_SLOT {
            return;
        }
        match &mut self.inner {
            Inner::Empty => {
                let mut slots = [0u16; SMALL];
                if let Some(first) = slots.first_mut() {
                    *first = slot;
                }
                self.inner = Inner::Small {
                    slots,
                    len: 1,
                    cur: 0,
                };
            }
            Inner::Small { slots, len, cur } => {
                if !insert_small(slots, len, cur, slot) {
                    self.spill_to_bits(slot);
                }
            }
            Inner::Bits { words, lo, hi } => {
                insert_bits(words, lo, hi, slot);
            }
        }
    }

    /// Adds every slot set in bitmap word `word` at word index `k`.
    pub(in crate::control) fn insert_word(&mut self, k: usize, word: u32) {
        if word == 0 || k >= SLOT_WORDS {
            return;
        }
        if let Inner::Bits { words, lo, hi } = &mut self.inner {
            if let Some(dst) = words.get_mut(k) {
                *dst |= word;
                let kb = k as u8;
                *lo = (*lo).min(kb);
                *hi = (*hi).max(kb + 1);
            }
            return;
        }
        let mut m = word;
        while m != 0 {
            let b = m.trailing_zeros() as usize;
            m &= m - 1;
            self.insert((32 * k + b) as u16);
        }
    }

    #[cold]
    #[inline(never)]
    fn spill_to_bits(&mut self, extra: u16) {
        let mut words = [0u32; SLOT_WORDS];
        let mut lo = SLOT_WORDS as u8;
        let mut hi = 0u8;
        if let Inner::Small { slots, len, cur } = &self.inner {
            let range = usize::from(*cur)..usize::from(*len);
            if let Some(active) = slots.get(range) {
                for &s in active {
                    insert_bits(&mut words, &mut lo, &mut hi, s);
                }
            }
        }
        insert_bits(&mut words, &mut lo, &mut hi, extra);
        self.inner = Inner::Bits { words, lo, hi };
    }

    /// The least slot left, without removing it.
    #[inline]
    pub(in crate::control) fn peek(&mut self) -> Option<u16> {
        match &mut self.inner {
            Inner::Empty => None,
            Inner::Small { slots, len, cur } => (*cur < *len)
                .then(|| slots.get(usize::from(*cur)).copied())
                .flatten(),
            Inner::Bits { words, lo, hi } => peek_bits(words, lo, *hi),
        }
    }

    /// Takes the least slot left.
    #[inline]
    pub(in crate::control) fn pop(&mut self) -> Option<u16> {
        match &mut self.inner {
            Inner::Empty => None,
            Inner::Small { slots, len, cur } => {
                if *cur < *len {
                    let s = slots.get(usize::from(*cur)).copied();
                    *cur += 1;
                    s
                } else {
                    None
                }
            }
            Inner::Bits { words, lo, hi } => pop_bits(words, lo, *hi),
        }
    }
}

#[inline(always)]
fn insert_small(slots: &mut [u16; SMALL], len: &mut u8, cur: &mut u8, slot: u16) -> bool {
    let (c, mut n) = (usize::from(*cur), usize::from(*len));
    let mut i = n;
    while i > c {
        let prev = slots.get(i - 1).copied().unwrap_or(0);
        if prev == slot {
            return true;
        }
        if prev < slot {
            break;
        }
        i -= 1;
    }
    if n == SMALL {
        if c == 0 {
            return false;
        }
        let mut k = 0usize;
        while c + k < n {
            let v = slots.get(c + k).copied();
            if let (Some(v), Some(dst)) = (v, slots.get_mut(k)) {
                *dst = v;
            }
            k += 1;
        }
        i -= c;
        n -= c;
        *cur = 0;
        *len = n as u8;
    }
    let mut j = n;
    while j > i {
        let v = slots.get(j - 1).copied();
        if let (Some(v), Some(dst)) = (v, slots.get_mut(j)) {
            *dst = v;
        }
        j -= 1;
    }
    if let Some(dst) = slots.get_mut(i) {
        *dst = slot;
        *len = (n + 1) as u8;
    }
    true
}

#[inline(always)]
fn insert_bits(words: &mut [u32; SLOT_WORDS], lo: &mut u8, hi: &mut u8, slot: u16) {
    let k = usize::from(slot) / 32;
    if let Some(w) = words.get_mut(k) {
        *w |= 1 << (slot % 32);
        let kb = k as u8;
        *lo = (*lo).min(kb);
        *hi = (*hi).max(kb + 1);
    }
}

#[cold]
#[inline(never)]
fn peek_bits(words: &[u32; SLOT_WORDS], lo: &mut u8, hi: u8) -> Option<u16> {
    while *lo < hi {
        let k = usize::from(*lo);
        let w = *words.get(k)?;
        if w != 0 {
            return Some((32 * k as u32 + w.trailing_zeros()) as u16);
        }
        *lo += 1;
    }
    None
}

#[cold]
#[inline(never)]
fn pop_bits(words: &mut [u32; SLOT_WORDS], lo: &mut u8, hi: u8) -> Option<u16> {
    while *lo < hi {
        let k = usize::from(*lo);
        let w = words.get_mut(k)?;
        if *w != 0 {
            let b = w.trailing_zeros();
            *w &= *w - 1;
            return Some((32 * k as u32 + b) as u16);
        }
        *lo += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_order_dedup_and_interleaved_pop() {
        let mut w = SlotWalk::empty();
        assert!(w.is_empty());
        assert_eq!(w.peek(), None);
        assert_eq!(w.pop(), None);

        for s in [400, 12, 99, 12, 400, 3, 250] {
            w.insert(s);
        }
        assert!(!w.is_empty());
        assert_eq!(w.peek(), Some(3));
        assert_eq!(w.pop(), Some(3));
        assert_eq!(w.pop(), Some(12));
        // Re-inserting a popped slot and a smaller slot works identically to a bitset.
        w.insert(12);
        w.insert(1);
        w.insert(99);
        assert_eq!(w.pop(), Some(1));
        assert_eq!(w.pop(), Some(12));
        assert_eq!(w.pop(), Some(99));
        assert_eq!(w.pop(), Some(250));
        assert_eq!(w.pop(), Some(400));
        assert!(w.is_empty());
        assert_eq!(w.pop(), None);
    }

    #[test]
    fn small_compacts_before_spill_and_spills_past_capacity() {
        let mut w = SlotWalk::empty();
        for s in (0..16u16).rev() {
            w.insert(s * 10);
        }
        assert_eq!(w.pop(), Some(0));
        assert_eq!(w.pop(), Some(10));
        // Two slots freed -> compaction avoids spill.
        w.insert(5);
        w.insert(200);
        assert!(matches!(w.inner, Inner::Small { .. }));
        // Inserting one more fills to 16, then a 17th spills to Bits.
        w.insert(300);
        assert!(matches!(w.inner, Inner::Bits { .. }));
        let mut got = [0u16; 20];
        let mut n = 0;
        while let Some(s) = w.pop() {
            got[n] = s;
            n += 1;
        }
        assert_eq!(
            &got[..n],
            &[
                5, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150, 200, 300
            ]
        );
        assert!(w.is_empty());
    }

    #[test]
    fn insert_word_matches_bits() {
        let mut w = SlotWalk::empty();
        w.insert_word(2, (1 << 5) | (1 << 0));
        w.insert_word(0, 1 << 31);
        assert_eq!(w.pop(), Some(31));
        assert_eq!(w.pop(), Some(64));
        assert_eq!(w.pop(), Some(69));
        assert_eq!(w.pop(), None);
    }
}
