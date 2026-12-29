//! The stickers on objects (CR 123.3, 123.5; [15](../../../../../docs/hld/15-everything-in.md), "Stickers").
//!
//! `StickerPut` puts sticker `c` (the card id of its sheet in the low 16 bits, its number on the sheet, 0 to 9,
//! above) of player `seat` on object `a`; `b` is the place of a name sticker's word (CR 123.6b). A row lives as
//! long as the sticker is there: a move to a public zone gives it the new object, one to a hidden zone or out of
//! the game frees it (CR 123.5, 400.7m), and a card that becomes part of a melded or merged permanent leaves its
//! stickers on that permanent (CR 123.5a, 123.5b).
//!
//! [`status::STICKERED`] on the slot says that a row names its object, so a move of any other object tests one bit
//! of the slot it has in hand.
//!
//! A sticker's timestamp is the later one of its row's and its object's: CR 613.7k gives it a new one right after
//! the object's when the object gets one, and stickers of one object keep their order, that of their rows' stamps.

use super::*;
use crate::store::d15_everything_in::Sticker;
use crate::zone::ZoneKind;

/// How many stickers a sheet has.
pub const PER_SHEET: u8 = 10;

/// The operand `c` of `StickerPut`: sticker `number` of the sheet with card id `sheet`.
pub const fn operand(sheet: u16, number: u8) -> u32 {
    sheet as u32 | (number as u32) << 16
}

/// Whether an object keeps its stickers in zone `z` (CR 123.5, 400.2).
pub fn is_public(z: u8, n: usize) -> bool {
    z != zone::NONE && !matches!(zone::kind(z, n), ZoneKind::Library | ZoneKind::Hand)
}

/// The rows in use of a pool with free mask `free`, with their indices.
pub fn rows<'a>(
    stickers: &'a [Sticker],
    free: &'a [u32],
) -> impl Iterator<Item = (usize, &'a Sticker)> {
    let used = |&(i, _): &(usize, &Sticker)| !zone::bit(free, i);
    stickers.iter().enumerate().filter(used)
}

fn to_bytes(r: &Sticker) -> [u8; Sticker::SIZE] {
    let mut b = [0u8; Sticker::SIZE];
    b[0..4].copy_from_slice(&r.obj.to_le_bytes());
    b[4..6].copy_from_slice(&r.sticker.to_le_bytes());
    b[6] = r.owner;
    b[7] = r.sticker_kind;
    b[8..12].copy_from_slice(&r.value.to_le_bytes());
    b[12..16].copy_from_slice(&r.ts.to_le_bytes());
    b
}

fn from_bytes(p: &[u8]) -> Option<Sticker> {
    let b: &[u8; Sticker::SIZE] = p.try_into().ok()?;
    Some(Sticker {
        obj: u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        sticker: u16::from_le_bytes([b[4], b[5]]),
        owner: b[6],
        sticker_kind: b[7],
        value: u32::from_le_bytes([b[8], b[9], b[10], b[11]]),
        ts: u32::from_le_bytes([b[12], b[13], b[14], b[15]]),
    })
}

/// The rows of one object as bits, row `i` at bit `i` (the pool has 64 at most).
fn of_object(r: &[Sticker], free: &[u32], obj: u32) -> u64 {
    rows(r, free)
        .filter(|(_, s)| s.obj == obj)
        .fold(0, |m, (i, _)| m | 1 << (i & 63))
}

impl<B: ?Sized> Regions<'_, B> {
    /// Whether the object in slot `si` has a sticker (CR 123.4).
    #[inline]
    pub(super) fn stickered(&self, si: usize) -> bool {
        let on = |s: &Slot| s.status & status::STICKERED != 0;
        self.slots.get(si).is_some_and(on)
    }

    /// The object in slot `si`, as its rows name it.
    pub(super) fn object(&self, si: usize) -> u32 {
        let incarnation = self.slots.get(si).map_or(0, |s| s.incarnation);
        let slot = si as u16;
        ObjRef { slot, incarnation }.to_u32()
    }

    /// Gives the rows of `was` to the object `now` in its new zone, or frees them for `None` (CR 123.5).
    #[cold]
    #[inline(never)]
    pub(super) fn stickers_put(&mut self, was: ObjRef, now: Option<ObjRef>) {
        let mut own = of_object(self.stickers, self.stickers_free, was.to_u32());
        while own != 0 {
            let row = own.trailing_zeros() as usize;
            own &= own - 1;
            let Some(r) = self.stickers.get_mut(row) else {
                continue;
            };
            match now {
                Some(o) => r.obj = o.to_u32(),
                None => {
                    *r = Sticker::ZERO;
                    zone::set_bit(self.stickers_free, row, true);
                }
            }
        }
    }
}

impl<B: MarkOps> Regions<'_, B> {
    fn save_sticker(&mut self, row: usize, batch: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let prior = self.stickers.get(row).map(to_bytes);
        let prior = prior.ok_or(EmitError::BadOperand(K::StickerPut))?;
        self.save::<{ region::POOLS }>(pool::STICKERS, Sticker::SIZE * row, &prior, batch)?;
        let w = self.stickers_free.get(row / 32).copied().unwrap_or(0);
        let at = 4 * (row / 32);
        self.save::<{ region::POOLS }>(pool::STICKERS_FREE, at, &w.to_le_bytes(), batch)
    }

    /// `StickerPut` (CR 123.3): the object must be in a public zone and `seat` its owner (CR 123.3b).
    #[cold]
    #[inline(never)]
    pub(super) fn fold_sticker_put(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let bad = EmitError::BadOperand(K::StickerPut);
        let si = self.live(ev.a)?;
        let owner = self.seat(ev, K::StickerPut)? as u8;
        let sl = self.slots.get(si).ok_or(EmitError::Stale(ev.a))?;
        let number = (ev.c() >> 16) as u8;
        if number >= PER_SHEET || sl.owner() != owner || !is_public(sl.zone, self.n) {
            return Err(bad);
        }
        let full = EmitError::Capacity(CapacityExceeded {
            what: Capacity::Stickers,
            need: 1,
            free: 0,
        });
        let row = crate::free_scan::first_set_from(self.stickers_free, 0, self.stickers.len());
        let row = row.ok_or(full)?;
        self.save_sticker(row, ev.batch)?;
        self.save_slot(si, slot_at::STATUS, 2, ev.batch)?;
        self.save_header(header_at::NEXT_TS, 4, ev.batch)?;
        let ts = self.header.next_ts;
        self.header.next_ts = ts.wrapping_add(1);
        zone::set_bit(self.stickers_free, row, false);
        if let Some(r) = self.stickers.get_mut(row) {
            *r = Sticker {
                obj: ev.a,
                sticker: ev.c() as u16,
                owner,
                sticker_kind: number,
                value: ev.b,
                ts,
            };
        }
        if let Some(sl) = self.slots.get_mut(si) {
            sl.status |= status::STICKERED;
        }
        let t = Touched {
            slot: Some(si as u16),
            ..Touched::default()
        };
        Ok((ObjRef::NONE, t))
    }

    /// Journals the rows of the object in slot `si`, which is about to move.
    #[inline]
    pub(super) fn stickers_save(&mut self, si: usize, batch: u16) -> Result<(), EmitError> {
        if self.stickered(si) {
            self.stickers_journal(si, batch)?;
        }
        Ok(())
    }

    #[cold]
    #[inline(never)]
    fn stickers_journal(&mut self, si: usize, batch: u16) -> Result<(), EmitError> {
        let mut own = of_object(self.stickers, self.stickers_free, self.object(si));
        while own != 0 {
            self.save_sticker(own.trailing_zeros() as usize, batch)?;
            own &= own - 1;
        }
        Ok(())
    }

    /// A stickered card that ceases to be an object of its own as part of the permanent `ev` names leaves its
    /// stickers on it (CR 123.5a, 123.5b). Its rows are journalled already ([`Self::stickers_save`]). Few moves have
    /// the cause `Cease`, so any other tests it alone.
    #[inline(always)] // As a call it cost 720 instructions a step of `trigger_wipe`.
    pub(super) fn stickers_join(
        &mut self,
        ev: &Event,
        si: usize,
        cause: Cause,
    ) -> Result<(), EmitError> {
        if cause != Cause::Cease {
            return Ok(());
        }
        self.join_whole(ev, si)
    }

    /// [`Self::stickers_join`] of a card that ceases to be.
    #[cold]
    #[inline(never)]
    fn join_whole(&mut self, ev: &Event, si: usize) -> Result<(), EmitError> {
        // Engine point (CR 123.5a): wrong, the stickers go with the card.
        if !self.stickered(si) || crate::mutant::on("joined-stickers-lost") {
            return Ok(());
        }
        let Some(crate::event::Gone::Part(whole)) = ev.gone() else {
            return Ok(());
        };
        let Ok(to) = self.live(whole.to_u32()) else {
            return Ok(());
        };
        self.save_slot(to, slot_at::STATUS, 2, ev.batch)?;
        self.stickers_put(ObjRef::from_u32(self.object(si)), Some(whole));
        if let Some(s) = self.slots.get_mut(si) {
            s.status &= !status::STICKERED;
        }
        if let Some(s) = self.slots.get_mut(to) {
            s.status |= status::STICKERED;
        }
        Ok(())
    }
}

/// Rollback of a `STICKERS` or `STICKERS_FREE` record.
pub(super) fn restore<B>(
    r: &mut Regions<'_, B>,
    d: &mut DerivedRegions<'_>,
    facets: &mut FacetSet,
    (target, off): (u16, usize),
    p: &[u8],
) -> bool {
    if target == pool::STICKERS {
        match (r.stickers.get_mut(off / Sticker::SIZE), from_bytes(p)) {
            (Some(x), Some(v)) if off.is_multiple_of(Sticker::SIZE) => {
                d.set_dirty_slot(ObjRef::from_u32(x.obj).slot as usize, facet::STICKERS);
                *x = v;
                d.set_dirty_slot(ObjRef::from_u32(v.obj).slot as usize, facet::STICKERS);
            }
            _ => return false,
        }
    } else {
        match (r.stickers_free.get_mut(off / 4), <[u8; 4]>::try_from(p)) {
            (Some(w), Ok(v)) if off.is_multiple_of(4) => *w = u32::from_le_bytes(v),
            _ => return false,
        }
    }
    *facets |= facet::STICKERS;
    true
}
