//! `LinkSet` and `LinkClear` (CR 607.1, 607.2a): the linked-ability pool
//! (05). `LinkSet` writes the record of (`a` the owner, `b` low half the link
//! id, `b` high half the value): an existing record of the same owner and
//! link takes the new value, else the lowest free row is allocated.
//! `LinkClear` frees row `c` and zeroes it, so no dead record reaches the
//! blob. The prior record and free word are journalled before any write.

use super::*;
use crate::store::d05_cast_resolve::LinkedAbilityRecord as Rec;

const SIZE: usize = 8;

/// Lowest link id reserved for engine marks (`gx_core::marks::link`'s
/// `ENGINE` range: chosen type/colour, unearth, echo, exert, ring level, and
/// the once-each-turn key at `>= 0x8000`). A per-turn mark (`PER_TURN`, below
/// this floor) is freed by the turn sweep, never here. CR 607 card-ability
/// links live below this (`0x0000..=0x00FF`) and may outlive their owner, so
/// reclamation never touches them.
const ENGINE_MARK_MIN: u16 = 0x7F00;

fn to_bytes(r: &Rec) -> [u8; SIZE] {
    let mut b = [0u8; SIZE];
    b[0..4].copy_from_slice(&r.owner.to_le_bytes());
    b[4..6].copy_from_slice(&r.link.to_le_bytes());
    b[6..8].copy_from_slice(&r.value.to_le_bytes());
    b
}

fn from_bytes(p: &[u8]) -> Option<Rec> {
    let b: &[u8; SIZE] = p.try_into().ok()?;
    Some(Rec {
        owner: u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        link: u16::from_le_bytes([b[4], b[5]]),
        value: u16::from_le_bytes([b[6], b[7]]),
    })
}

fn used(free: &[u32], i: usize) -> bool {
    free.get(i / 32).is_some_and(|w| w & (1 << (i % 32)) == 0)
}

impl<B: MarkOps> Regions<'_, B> {
    fn save_link(&mut self, row: usize, batch: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let prior = self
            .links
            .get(row)
            .map(to_bytes)
            .ok_or(EmitError::BadOperand(K::LinkSet))?;
        self.save::<{ region::POOLS }>(pool::LINKS, SIZE * row, &prior, batch)
    }

    fn save_link_free(&mut self, row: usize, batch: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let w = self.links_free.get(row / 32).copied().unwrap_or(0);
        self.save::<{ region::POOLS }>(pool::LINKS_FREE, 4 * (row / 32), &w.to_le_bytes(), batch)
    }

    /// Cold fallback when `links_free` has no free row: reclaims the lowest
    /// row holding a dead engine-mark record (`link >= ENGINE_MARK_MIN`) whose
    /// owner `ObjRef` no longer resolves (CR 400.7), preserving CR 607
    /// card-ability links (`0x0000..=0x00FF`).
    #[cold]
    #[inline(never)]
    fn reclaim_dead_mark(&self) -> Option<usize> {
        (0..self.links.len()).find(|&i| {
            self.links
                .get(i)
                .is_some_and(|r| r.link >= ENGINE_MARK_MIN && self.live(r.owner).is_err())
        })
    }

    /// `LinkSet`: the owner must be live (CR 400.7).
    pub(super) fn fold_link_set(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let si = self.live(ev.a)?;
        let (link, value) = ((ev.b & 0xFFFF) as u16, (ev.b >> 16) as u16);
        let same = |r: &Rec| r.owner == ev.a && r.link == link;
        let found = (0..self.links.len())
            .find(|&i| used(self.links_free, i) && self.links.get(i).is_some_and(same));
        let full = EmitError::Capacity(CapacityExceeded {
            what: Capacity::Record,
            need: 1,
            free: 0,
        });
        let (row, fresh) = match found {
            Some(i) => (i, false),
            None => match (0..self.links.len()).find(|&i| !used(self.links_free, i)) {
                Some(i) => (i, true),
                None => (self.reclaim_dead_mark().ok_or(full)?, false),
            },
        };
        self.save_link(row, ev.batch)?;
        if fresh {
            self.save_link_free(row, ev.batch)?;
            if let Some(w) = self.links_free.get_mut(row / 32) {
                *w &= !(1 << (row % 32));
            }
        }
        if let Some(r) = self.links.get_mut(row) {
            *r = Rec {
                owner: ev.a,
                link,
                value,
            };
        }
        Ok((ObjRef::NONE, touched(si as u16)))
    }

    /// `LinkClear`: row `c` must be in use.
    pub(super) fn fold_link_clear(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let row = ev.c() as usize;
        let Some(owner) = self.links.get(row).map(|r| r.owner) else {
            return Err(EmitError::BadOperand(K::LinkClear));
        };
        if !used(self.links_free, row) {
            return Err(EmitError::BadOperand(K::LinkClear));
        }
        self.save_link(row, ev.batch)?;
        self.save_link_free(row, ev.batch)?;
        if let Some(w) = self.links_free.get_mut(row / 32) {
            *w |= 1 << (row % 32);
        }
        if let Some(r) = self.links.get_mut(row) {
            *r = Rec::ZERO;
        }
        Ok((ObjRef::NONE, touched(ObjRef::from_u32(owner).slot)))
    }
}

/// A fold that wrote the linked-ability pool, dirtying the owner's slot.
fn touched(slot: u16) -> Touched {
    Touched {
        slot: Some(slot),
        ..Touched::default()
    }
}

/// Rollback of a `LINKS` or `LINKS_FREE` record.
pub(super) fn restore<B: MarkOps>(
    r: &mut Regions<'_, B>,
    d: &mut DerivedRegions<'_>,
    facets: &mut FacetSet,
    target: u16,
    off: usize,
    p: &[u8],
) -> bool {
    if target == pool::LINKS {
        let row = off / SIZE;
        match (r.links.get_mut(row), from_bytes(p)) {
            (Some(x), Some(v)) if off.is_multiple_of(SIZE) => {
                d.set_dirty_slot(ObjRef::from_u32(x.owner).slot as usize, facet::LINK);
                *x = v;
                d.set_dirty_slot(ObjRef::from_u32(v.owner).slot as usize, facet::LINK);
            }
            _ => return false,
        }
    } else {
        match (r.links_free.get_mut(off / 4), <[u8; 4]>::try_from(p)) {
            (Some(w), Ok(v)) if off.is_multiple_of(4) => *w = u32::from_le_bytes(v),
            _ => return false,
        }
    }
    *facets |= facet::LINK;
    true
}
