//! The library-order folds (03 "Event kinds", zone group): `LibraryOrder`
//! (scry, CR 701.22a; surveil, CR 701.25a) and `LibraryRandomBottom`
//! (put on the bottom in a random order, CR 401.4, 701.20d, 701.20e). `LookAt` is folded
//! in `known`.
//!
//! - `LibraryOrder seat, c`: the payload at `c` is a header word and `count`
//!   slot ids. The header is [`order_head`]: `count` in its low byte and
//!   [`ORDER_BOTTOM`] when the listed cards go to the bottom. The listed
//!   cards (all in `seat`'s library, none twice) become the first `count`
//!   cards of the library in the listed order, or the last `count`; every
//!   other card keeps its relative order. The fold rewrites the library's
//!   `ORDER` only: no object is made, no incarnation changes, no zone-change
//!   or shuffle row exists (so none is heard), and `KNOWN` is left alone:
//!   whoever orders cards out of sight hides them with `Conceal` rows.
//!   It is journalled as one `ORDER` record (remove at, insert at) per listed
//!   card, which rollback inverts in reverse, byte for byte.
//! - `LibraryRandomBottom seat, c`: the payload at `c` is a `u16` `count`
//!   (`1 <= count <= MAX_SHUFFLE`) followed by `count` slot ids (all in
//!   `seat`'s library, none twice). It rotates the listed cards to the bottom
//!   in listed order (first listed highest among the placed cards), clears
//!   each placed card's `known` mask and `status::REVEALED` bit (CR 701.20d,
//!   701.20e: reordered revealed or looked-at cards stop being so), and
//!   advances each placed card's `incarnation` (CR 701.20d: they become new
//!   objects) so prior knowledge or references cannot track them.

use super::*;

/// The kinds this file folds.
pub const FOLDS: u128 = K::LibraryOrder.mask() | K::LibraryRandomBottom.mask();

/// The header bit of a `LibraryOrder` payload: the cards go to the bottom.
pub const ORDER_BOTTOM: u16 = 0x100;

/// The header word of a `LibraryOrder` payload: `count` cards, to the bottom
/// when `bottom` (the slot ids follow it).
pub const fn order_head(count: u8, bottom: bool) -> u16 {
    count as u16 | if bottom { ORDER_BOTTOM } else { 0 }
}

/// A position in the library segment no slot has.
const NOT_IN: u16 = u16::MAX;

/// A bitset over slot ids below [`MAX_SHUFFLE`], on the stack.
struct SlotBits([u64; MAX_SHUFFLE / 64]);

impl SlotBits {
    const fn new() -> Self {
        Self([0; MAX_SHUFFLE / 64])
    }

    /// Adds `slot`; false when it was present or is out of range.
    fn insert(&mut self, slot: u16) -> bool {
        let i = usize::from(slot);
        match self.0.get_mut(i / 64) {
            Some(w) if *w & (1 << (i % 64)) == 0 => {
                *w |= 1 << (i % 64);
                true
            }
            _ => false,
        }
    }

    fn has(&self, slot: u16) -> bool {
        let i = usize::from(slot);
        self.0
            .get(i / 64)
            .is_some_and(|w| *w & (1 << (i % 64)) != 0)
    }
}

/// Whether `words` lists any slot id more than once.
fn has_dups(words: &[u16]) -> bool {
    words
        .iter()
        .enumerate()
        .any(|(i, w)| words.iter().skip(i + 1).any(|x| x == w))
}

impl<B: MarkOps> Regions<'_, B> {
    fn save_order_move(
        &mut self,
        h: usize,
        slot: u16,
        pf: usize,
        pt: usize,
        batch: u16,
    ) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let (pf, pt) = ((pf as u16).to_le_bytes(), (pt as u16).to_le_bytes());
        let rec = [
            ORDER_REMOVED | ORDER_INSERTED,
            h as u8,
            pf[0],
            pf[1],
            h as u8,
            0,
            pt[0],
            pt[1],
        ];
        self.save::<{ region::ORDER }>(slot, 0, &rec, batch)
    }

    /// Validates a `LibraryRandomBottom` payload in `O(K + L)`: no slot id
    /// listed twice, each in `seg` (its position there in `pos`) and none at
    /// its last incarnation. Sets `moved` to the listed ids.
    fn check_random_bottom_words(
        &self,
        pos: &[u16; MAX_SHUFFLE],
        words: &[u16],
        moved: &mut SlotBits,
        bad: EmitError,
    ) -> Result<(), EmitError> {
        for &slot in words {
            if !moved.insert(slot) {
                return Err(bad);
            }
        }
        for &slot in words {
            if pos.get(usize::from(slot)).is_none_or(|&p| p == NOT_IN) {
                return Err(bad);
            }
            let sl = self.slots.get(usize::from(slot)).ok_or(bad)?;
            if sl.incarnation == u16::MAX {
                return Err(super::moves::incarnation_wrap());
            }
        }
        Ok(())
    }

    fn save_random_bottom_slots(&mut self, words: &[u16], batch: u16) -> Result<(), EmitError> {
        for &slot in words {
            let si = usize::from(slot);
            self.save_slot(si, slot_at::INCARNATION, 2, batch)?;
            self.save_slot(si, slot_at::KNOWN, 1, batch)?;
            if self
                .slots
                .get(si)
                .is_some_and(|sl| sl.status & status::REVEALED != 0)
            {
                self.save_slot(si, slot_at::STATUS, 2, batch)?;
            }
        }
        Ok(())
    }

    /// `LibraryOrder` (CR 701.22a, 701.25a): see the module doc.
    pub(super) fn fold_library_order(
        &mut self,
        ev: &Event,
        payload: &[u16],
    ) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::LibraryOrder;
        let bad = EmitError::BadOperand(k);
        let s = self.seat(ev, k)?;
        let h = zone::header_of(self.index, zone::library(s)).ok_or(bad)?;
        let hdr = self.zones.get(h).ok_or(bad)?;
        let (start, len) = (hdr.start as usize, hdr.len as usize);
        if len > MAX_SHUFFLE {
            return Err(bad);
        }
        let at = ev.c() as usize;
        let head = *payload.get(at).ok_or(bad)?;
        if head & !(ORDER_BOTTOM | 0xff) != 0 {
            return Err(bad);
        }
        let bottom = head & ORDER_BOTTOM != 0;
        let count = usize::from(head & 0xff);
        let words = payload.get(at + 1..at + 1 + count).ok_or(bad)?;
        if count == 0 || count > len || has_dups(words) {
            return Err(bad);
        }
        let mut work = [0u16; MAX_SHUFFLE];
        let seg = work.get_mut(..len).ok_or(bad)?;
        seg.copy_from_slice(self.order.get(start..start + len).ok_or(bad)?);
        // Each listed card moves to the end it names, the last of a top
        // order first so the first listed card ends on top.
        for i in 0..count {
            let slot = if bottom {
                words.get(i)
            } else {
                words.get(count - 1 - i)
            }
            .copied()
            .ok_or(bad)?;
            let q = seg.iter().position(|&x| x == slot).ok_or(bad)?;
            let pt = if bottom { len - 1 } else { 0 };
            self.save_order_move(h, slot, q, pt, ev.batch)?;
            if bottom {
                if let Some(t) = seg.get_mut(q..) {
                    t.rotate_left(1);
                }
            } else if let Some(t) = seg.get_mut(..=q) {
                t.rotate_right(1);
            }
        }
        if let Some(dst) = self.order.get_mut(start..start + len) {
            dst.copy_from_slice(seg);
        }
        Ok((
            ObjRef::NONE,
            Touched {
                library: Some(s as u8),
                ..Touched::default()
            },
        ))
    }

    /// `LibraryRandomBottom` (CR 401.4, 701.20d, 701.20e): see the module doc.
    #[inline(never)]
    pub(super) fn fold_library_random_bottom(
        &mut self,
        ev: &Event,
        payload: &[u16],
    ) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::LibraryRandomBottom;
        let bad = EmitError::BadOperand(k);
        let s = self.seat(ev, k)?;
        let h = zone::header_of(self.index, zone::library(s)).ok_or(bad)?;
        let hdr = self.zones.get(h).ok_or(bad)?;
        let (start, len) = (hdr.start as usize, hdr.len as usize);
        if len > MAX_SHUFFLE {
            return Err(bad);
        }
        let at = ev.c() as usize;
        let count = usize::from(*payload.get(at).ok_or(bad)?);
        if count == 0 || count > len {
            return Err(bad);
        }
        let end = at
            .checked_add(1)
            .and_then(|x| x.checked_add(count))
            .ok_or(bad)?;
        let words = payload.get(at + 1..end).ok_or(bad)?;
        let seg = self.order.get(start..start + len).ok_or(bad)?;
        // Position of each library slot in `seg`, so membership and the
        // journalled positions need no scan (O(K + L), not O(K * L)).
        let mut pos = [NOT_IN; MAX_SHUFFLE];
        for (i, &sl) in seg.iter().enumerate() {
            if let Some(p) = pos.get_mut(usize::from(sl)) {
                *p = i as u16;
            }
        }
        let mut moved = SlotBits::new();
        self.check_random_bottom_words(&pos, words, &mut moved, bad)?;
        // The listed cards leave in listed order for the bottom; the rest
        // keep their relative order above them.
        let mut work = [0u16; MAX_SHUFFLE];
        let mut n = 0;
        for &sl in seg {
            if !moved.has(sl)
                && let Some(w) = work.get_mut(n)
            {
                *w = sl;
                n += 1;
            }
        }
        for &sl in words {
            if let Some(w) = work.get_mut(n) {
                *w = sl;
                n += 1;
            }
        }
        if self.mb.is_open() {
            // Each card's position when its turn comes: its place in `seg`
            // less the listed cards already sent to the bottom ahead of it,
            // counted by a Fenwick tree over `seg` positions.
            let mut tree = [0u16; MAX_SHUFFLE + 1];
            for &slot in words {
                let p = usize::from(pos.get(usize::from(slot)).copied().ok_or(bad)?);
                let (mut ahead, mut i) = (0usize, p);
                while i > 0 {
                    ahead += usize::from(tree.get(i).copied().ok_or(bad)?);
                    i &= i - 1;
                }
                i = p + 1;
                while let Some(t) = tree.get_mut(i) {
                    *t += 1;
                    i += i.isolate_lowest_one();
                }
                self.save_order_move(h, slot, p - ahead, len - 1, ev.batch)?;
            }
        }
        self.save_random_bottom_slots(words, ev.batch)?;
        if let (Some(dst), Some(src)) = (self.order.get_mut(start..start + len), work.get(..len)) {
            dst.copy_from_slice(src);
        }
        for &slot in words {
            if let Some(sl) = self.slots.get_mut(usize::from(slot)) {
                sl.incarnation = zone::next_incarnation(sl.incarnation);
                sl.known = 0;
                sl.status &= !status::REVEALED;
            }
        }
        Ok((
            ObjRef::NONE,
            Touched {
                library: Some(s as u8),
                ..Touched::default()
            },
        ))
    }
}
