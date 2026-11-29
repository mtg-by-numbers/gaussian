//! `derived`'s dirty bits and generations, as `emit` sees them (03, D11).

use crate::event::facet::{self, FacetSet};
use crate::event::{EventKind, WRITES};

/// View generations in `derived` (16, after the 64 facet generations; D11).
pub const VIEWS: usize = 16;

/// The view-generation word that holds the **fresh mask** (03 "Incremental
/// behaviour", 14 "Incremental behaviour"): bit `v` set means view `v` was
/// fresh at its last pull and no facet it reads has been bumped since. Every
/// [`DerivedRegions::bump`] clears the bits of the views that read a bumped
/// facet; a zeroed `derived` (a new epoch, a blob import) has no bit set, so
/// every view is re-checked. It is a cache of "nothing to do", never a
/// generation: the decision tag and the stamps never read it.
pub const FRESH_WORD: usize = VIEWS - 1;

/// The store facets each view reads, on slots or seats, by view id (06 to 09;
/// gx-view's `derive::SPECS` asserts its inputs equal these at compile time).
/// Views 5 to 15 read nothing yet.
pub const VIEW_READS: [FacetSet; VIEWS] = [
    // ce (06)
    facet::ZONE
        | facet::CE
        | facet::CHARS_BASE
        | facet::CONTROLLER
        | facet::TIMESTAMP
        | facet::PHASING
        | facet::FACE_DOWN,
    // chars (06)
    facet::ZONE
        | facet::INCARNATION
        | facet::CHARS_BASE
        | facet::COUNTERS
        | facet::TIMESTAMP
        | facet::ATTACH
        | facet::CONTROLLER
        | facet::OWNER
        | facet::DESIGNATION
        | facet::CE
        | facet::TAPPED
        | facet::PHASING
        | facet::FACE_DOWN
        | facet::COMBAT
        | facet::CONTROL_SINCE
        | facet::STACK,
    // trig_index (08)
    facet::ZONE
        | facet::INCARNATION
        | facet::CHARS_BASE
        | facet::PHASING
        | facet::FACE_DOWN
        | facet::DELAYED,
    // repl_index (07)
    facet::ZONE
        | facet::INCARNATION
        | facet::CHARS_BASE
        | facet::PHASING
        | facet::FACE_DOWN
        | facet::SHIELDS
        | facet::CE,
    // sba_cand (09)
    facet::ZONE
        | facet::INCARNATION
        | facet::DAMAGE
        | facet::DEATHTOUCHED
        | facet::COUNTERS
        | facet::CONTROLLER
        | facet::PHASING
        | facet::LIFE
        | facet::SEAT_COUNTERS
        | facet::SEAT_STATUS
        | facet::CMDR_DAMAGE
        | facet::GAME
        | facet::DESIGNATION,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
];

/// The views a bump of facets `f` makes stale: those whose [`VIEW_READS`]
/// meet `f`, as a mask of view bits.
pub const fn stale_of(f: FacetSet) -> u32 {
    let (mut m, mut bit) = (0u32, 1u32);
    let mut rest: &[FacetSet] = &VIEW_READS;
    while let [r, tail @ ..] = rest {
        if *r & f != 0 {
            m |= bit;
        }
        bit <<= 1;
        rest = tail;
    }
    m
}

/// [`stale_of`] of each kind's write-set, by kind ordinal: what `emit` clears
/// from the fresh mask (one load per event).
pub const STALES: [u32; 128] = {
    let mut t = [0u32; 128];
    let mut out: &mut [u32] = &mut t;
    let mut src: &[FacetSet] = &WRITES;
    while let ([o, out_tail @ ..], [w, src_tail @ ..]) = (out, src) {
        *o = stale_of(*w);
        out = out_tail;
        src = src_tail;
    }
    t
};

/// Every facet some view reads.
const ANY_READ: FacetSet = {
    let mut m = 0;
    let mut rest: &[FacetSet] = &VIEW_READS;
    while let [r, tail @ ..] = rest {
        m |= *r;
        rest = tail;
    }
    m
};

// No view reads `CONTROL`, so `emit` dropping it from a write-set (no set
// sweep) leaves [`STALES`] exact; frame and decision writes keep views fresh.
const _: () = assert!(stale_of(facet::CONTROL) == 0);
const _: () = assert!(stale_of(EventKind::FrameSet.writes()) == 0);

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
    /// The fresh mask ([`FRESH_WORD`]).
    #[inline]
    pub fn fresh(&self) -> u32 {
        self.generation(64 + FRESH_WORD)
    }
    /// Replaces the fresh mask: `gx-view`'s pull sets the bits of the views
    /// it found or made fresh and clears their dependents' (D4).
    #[inline]
    pub fn set_fresh(&mut self, m: u32) {
        let at = 4 * (64 + FRESH_WORD);
        if let Some(b) = self.generations.get_mut(at..at + 4) {
            b.copy_from_slice(&m.to_le_bytes());
        }
    }
    /// Clears the fresh bits `views`.
    #[inline]
    pub fn unfresh(&mut self, views: u32) {
        let m = self.fresh();
        if m & views != 0 {
            self.set_fresh(m & !views);
        }
    }
    /// One more generation for every facet in `f`, and every view reading
    /// one of them leaves the fresh mask. Generations only go up within a
    /// game epoch (D11); a u32 wraps after 2^32 bumps of one facet.
    #[inline]
    pub fn bump(&mut self, f: FacetSet) {
        // Coarse on purpose: a bump outside `emit` (rollback, a test) that
        // meets any view's reads clears the whole mask; almost every such
        // facet reaches `chars`, which every later view depends on.
        if f & ANY_READ != 0 {
            self.set_fresh(0);
        }
        self.bump_only(f);
    }
    /// [`Self::bump`] with the stale views given (`emit`'s [`STALES`] row).
    #[inline]
    pub(super) fn bump_stale(&mut self, f: FacetSet, stale: u32) {
        self.unfresh(stale);
        self.bump_only(f);
    }
    #[inline]
    fn bump_only(&mut self, f: FacetSet) {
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
