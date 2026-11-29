//! `derived`'s dirty bits and generations, as `emit` sees them (03, D11).

use crate::event::facet::FacetSet;

/// View generations in `derived` (16, after the 64 facet generations; D11).
pub const VIEWS: usize = 16;

/// `derived`'s dirty bits and generations (03, D11).
pub struct DerivedRegions<'a> {
    /// u64 facet masks, LE: slots `0..S`, then seats.
    pub dirty: &'a mut [u8],
    /// u32 generations, LE: 64 facets, then 16 views.
    pub generations: &'a mut [u8],
    /// Slot count S.
    pub s: usize,
}

impl DerivedRegions<'_> {
    #[inline]
    pub(super) fn or_mask(&mut self, i: usize, f: FacetSet) {
        if let Some(b) = self.dirty.get_mut(8 * i..8 * i + 8) {
            let mut w = [0u8; 8];
            w.copy_from_slice(b);
            b.copy_from_slice(&(u64::from_le_bytes(w) | f).to_le_bytes());
        }
    }
    #[inline]
    pub(super) fn mask(&self, i: usize) -> FacetSet {
        let mut w = [0u8; 8];
        if let Some(b) = self.dirty.get(8 * i..8 * i + 8) {
            w.copy_from_slice(b);
        }
        u64::from_le_bytes(w)
    }
    /// Sets dirty facets `f` of slot `slot`.
    #[inline]
    pub fn set_dirty_slot(&mut self, slot: usize, f: FacetSet) {
        if slot < self.s {
            self.or_mask(slot, f);
        }
    }
    /// Sets dirty facets `f` of seat `seat`.
    #[inline]
    pub fn set_dirty_seat(&mut self, seat: usize, f: FacetSet) {
        self.or_mask(self.s + seat, f);
    }
    /// Slot `slot`'s dirty facets.
    #[inline]
    pub fn dirty_slot(&self, slot: usize) -> FacetSet {
        self.mask(slot)
    }
    /// Seat `seat`'s dirty facets.
    #[inline]
    pub fn dirty_seat(&self, seat: usize) -> FacetSet {
        self.mask(self.s + seat)
    }
    /// Facet bit `bit`'s generation.
    #[inline]
    pub fn generation(&self, bit: usize) -> u32 {
        let mut w = [0u8; 4];
        if let Some(b) = self.generations.get(4 * bit..4 * bit + 4) {
            w.copy_from_slice(b);
        }
        u32::from_le_bytes(w)
    }
    /// Clears facets `f` of slot `slot` and returns the ones that were set:
    /// a view consumes the dirty bits it refreshed from (03 "Incremental behaviour").
    #[inline]
    pub fn take_slot(&mut self, slot: usize, f: FacetSet) -> FacetSet {
        if slot >= self.s {
            return 0;
        }
        self.take(slot, f)
    }
    /// Clears facets `f` of seat `seat` and returns the ones that were set.
    #[inline]
    pub fn take_seat(&mut self, seat: usize, f: FacetSet) -> FacetSet {
        self.take(self.s + seat, f)
    }
    #[inline]
    pub(super) fn take(&mut self, i: usize, f: FacetSet) -> FacetSet {
        let had = self.mask(i);
        if let Some(b) = self.dirty.get_mut(8 * i..8 * i + 8) {
            b.copy_from_slice(&(had & !f).to_le_bytes());
        }
        had & f
    }
    /// Clears facets `f` on every slot, seats untouched: [`Self::take_slot`]
    /// for each slot in one pass over the slot masks.
    #[inline]
    pub fn take_slots(&mut self, f: FacetSet) {
        let end = (8 * self.s).min(self.dirty.len());
        if let Some(b) = self.dirty.get_mut(..end) {
            for w in b.as_chunks_mut::<8>().0 {
                *w = (u64::from_le_bytes(*w) & !f).to_le_bytes();
            }
        }
    }
    /// Clears facets `f` on every slot and seat (a view that rebuilt in full).
    #[inline]
    pub fn clear_all(&mut self, f: FacetSet) {
        for w in self.dirty.as_chunks_mut::<8>().0 {
            *w = (u64::from_le_bytes(*w) & !f).to_le_bytes();
        }
    }
    /// View `v`'s generation (16 views after the 64 facets, D11).
    #[inline]
    pub fn view_generation(&self, v: usize) -> u32 {
        if v >= VIEWS {
            return 0;
        }
        self.generation(64 + v)
    }
    /// One more generation for view `v` (0 to 15), after it refreshed; never down (D11).
    #[inline]
    pub fn bump_view(&mut self, v: usize) {
        if v >= VIEWS {
            return;
        }
        let at = 4 * (64 + v);
        let g = self.generation(64 + v).wrapping_add(1);
        if let Some(b) = self.generations.get_mut(at..at + 4) {
            b.copy_from_slice(&g.to_le_bytes());
        }
    }
    /// One more generation for every facet in `f`. Generations only go up
    /// within a game epoch (D11); a u32 wraps after 2^32 bumps of one facet.
    #[inline]
    pub fn bump(&mut self, f: FacetSet) {
        let mut m = f;
        while m != 0 {
            let bit = m.trailing_zeros() as usize;
            let g = self.generation(bit).wrapping_add(1);
            if let Some(b) = self.generations.get_mut(4 * bit..4 * bit + 4) {
                b.copy_from_slice(&g.to_le_bytes());
            }
            m &= m - 1;
        }
    }
}
