//! The library-order fold (03 "Event kinds", zone group): `LibraryOrder`
//! (scry, CR 701.22a; surveil, CR 701.25a). `LookAt` is folded in `known`.
//!
//! - `LibraryOrder seat, c`: the payload at `c` is a header word and `count`
//!   slot ids. The header is [`order_head`]: `count` in its low byte and
//!   [`ORDER_BOTTOM`] when the listed cards go to the bottom. The listed
//!   cards (all in `seat`'s library, none twice) become the first `count`
//!   cards of the library in the listed order, or the last `count`; every
//!   other card keeps its relative order. The fold rewrites the library's
//!   `ORDER` only: no object is made, no incarnation changes, no zone-change
//!   or shuffle row exists (so none is heard), and `KNOWN` is left alone.
//!   It is journalled as one `ORDER` record (remove at, insert at) per listed
//!   card, which rollback inverts in reverse, byte for byte.

use super::*;

/// The kinds this file folds.
pub const FOLDS: u128 = K::LibraryOrder.mask();

/// The header bit of a `LibraryOrder` payload: the cards go to the bottom.
pub const ORDER_BOTTOM: u16 = 0x100;

/// The header word of a `LibraryOrder` payload: `count` cards, to the bottom
/// when `bottom` (the slot ids follow it).
pub const fn order_head(count: u8, bottom: bool) -> u16 {
    count as u16 | if bottom { ORDER_BOTTOM } else { 0 }
}

impl<B: MarkOps> Regions<'_, B> {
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
        if count == 0 || count > len {
            return Err(bad);
        }
        // No card twice.
        if words
            .iter()
            .enumerate()
            .any(|(i, w)| words.iter().skip(i + 1).any(|x| x == w))
        {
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
            if self.mb.is_open() {
                let (pf, pt) = ((q as u16).to_le_bytes(), (pt as u16).to_le_bytes());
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
                self.save::<{ region::ORDER }>(slot, 0, &rec, ev.batch)?;
            }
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
}
