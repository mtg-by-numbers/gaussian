//! The slot walk of a cast listing.

use gx_state::event::EmitStore;
use gx_state::zone;

/// The slots a listing visits, taken back least first (B-F17, B-F52): a
/// bit per slot over the largest layout's slots, and the range of words
/// written, so a listing reads the words its cards touch and no other.
pub(in crate::control) struct SlotWalk {
    pub(in crate::control) words: [u32; super::super::activate::SLOT_WORDS],
    pub(in crate::control) lo: usize,
    pub(in crate::control) hi: usize,
}

impl SlotWalk {
    /// An empty walk.
    pub(in crate::control) const fn empty() -> Self {
        Self {
            words: [0; super::super::activate::SLOT_WORDS],
            lo: super::super::activate::SLOT_WORDS,
            hi: 0,
        }
    }

    /// `seat`'s hand, in one pass over its segment.
    pub(in crate::control) fn hand<G: EmitStore>(g: &mut G, seat: u8) -> Self {
        let mut w = Self::empty();
        w.add_hand(g, seat);
        w
    }

    /// Adds `seat`'s hand, in one pass over its segment: [`hand`](Self::hand)
    /// for a walk already in place, so no copy of it is made.
    pub(in crate::control) fn add_hand<G: EmitStore>(&mut self, g: &mut G, seat: u8) {
        let r = g.regions();
        for &s in zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat))) {
            self.insert(s);
        }
    }

    /// Adds `slot`.
    pub(in crate::control) fn insert(&mut self, slot: u16) {
        let k = usize::from(slot) / 32;
        if let Some(w) = self.words.get_mut(k) {
            *w |= 1 << (slot % 32);
            self.lo = self.lo.min(k);
            self.hi = self.hi.max(k + 1);
        }
    }

    /// The least slot left, without removing it.
    pub(in crate::control) fn peek(&mut self) -> Option<u16> {
        while self.lo < self.hi {
            let w = *self.words.get(self.lo)?;
            if w != 0 {
                return Some((32 * self.lo as u32 + w.trailing_zeros()) as u16);
            }
            self.lo += 1;
        }
        None
    }

    /// Takes the least slot left.
    pub(in crate::control) fn pop(&mut self) -> Option<u16> {
        while self.lo < self.hi {
            let w = self.words.get_mut(self.lo)?;
            if *w != 0 {
                let b = w.trailing_zeros();
                *w &= *w - 1;
                return Some((32 * self.lo as u32 + b) as u16);
            }
            self.lo += 1;
        }
        None
    }
}
