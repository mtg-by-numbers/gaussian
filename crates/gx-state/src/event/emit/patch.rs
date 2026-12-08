//! `PatchAdd` fold and patch-pool reference counts (11 "Patch lifetime",
//! CR 707.9b, 707.3, 608.2h, 111.7).
//!
//! Patch ids are 1-based (`0` is none; id `k` is pool row `k - 1` and free bit
//! `k - 1`). Only event folds change `refs`. `PatchAdd` takes a free record
//! and adds one to its parent's `refs` (a child patch is a holder); the other
//! holders (`CeRecord`s, slot bases, LKI images) and the frees come with
//! their folds.

use super::*;
use crate::store::d11_copy_faces::Patch;

/// u16 words of a staged `PatchAdd` payload: `[parent as u16, template]`.
pub const PATCH_WORDS: usize = 2;

const MAX_PATCHES: usize = 80;
const _: () = assert!(crate::store::n8::S / 16 <= MAX_PATCHES);

/// Stages `{parent, template}` into two `u16` words for `PatchAdd`.
pub fn patch_to_words(parent: u8, template: u16, out: &mut [u16]) -> bool {
    let Some([w0, w1, ..]) = out.get_mut(..) else {
        return false;
    };
    (*w0, *w1) = (u16::from(parent), template);
    true
}

/// Decodes `{parent, template}` from a staged `PatchAdd` payload.
pub fn patch_from_words(w: &[u16]) -> Option<(u8, u16)> {
    let &[w0, w1, ..] = w else { return None };
    Some((u8::try_from(w0).ok()?, w1))
}

/// A `Patch` record as its 24 spec bytes.
pub fn patch_to_bytes(p: &Patch) -> [u8; Patch::SIZE] {
    let mut b = [0u8; Patch::SIZE];
    (b[0], b[1]) = (p.parent, p.refs);
    b[2..4].copy_from_slice(&p.template.to_le_bytes());
    b[4..24].copy_from_slice(&p.reserve);
    b
}

/// A `Patch` record from its 24 spec bytes.
pub fn patch_from_bytes(p: &[u8]) -> Option<Patch> {
    let b: &[u8; Patch::SIZE] = p.try_into().ok()?;
    let mut reserve = [0u8; 20];
    reserve.copy_from_slice(&b[4..24]);
    Some(Patch {
        parent: b[0],
        refs: b[1],
        template: u16::from_le_bytes([b[2], b[3]]),
        reserve,
    })
}

/// Lowest free 1-based patch id in `patches_free` (`1..=len`), or `None`.
pub fn alloc_patch(patches_free: &[u32], len: usize) -> Option<u8> {
    crate::free_scan::first_set_from(patches_free, 0, len).and_then(|i| u8::try_from(i + 1).ok())
}

fn is_free(words: &[u32], i: usize) -> bool {
    words.get(i / 32).is_none_or(|w| w & (1 << (i % 32)) != 0)
}

fn cap(need: u32) -> EmitError {
    EmitError::Capacity(CapacityExceeded {
        what: Capacity::Patch,
        need,
        free: 0,
    })
}

impl<B: MarkOps> Regions<'_, B> {
    fn save_patch(&mut self, row: usize, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let prior = self.patches.get(row).map(patch_to_bytes).ok_or(cap(1))?;
        self.save::<{ region::POOLS }>(pool::PATCHES, Patch::SIZE * row, &prior, ev)
    }

    fn save_patch_free(&mut self, row: usize, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let w = self.patches_free.get(row / 32).copied().unwrap_or(0);
        self.save::<{ region::POOLS }>(pool::PATCHES_FREE, 4 * (row / 32), &w.to_le_bytes(), ev)
    }

    /// `PatchAdd` (ordinal 128, internal; CR 707.9b): allocates patch id `c`
    /// with staged `{parent, template}` at `a`, linking `parent` if nonzero.
    pub(super) fn fold_patch_add(
        &mut self,
        ev: &Event,
        payload: &[u16],
    ) -> Result<(ObjRef, Touched), EmitError> {
        let bad = EmitError::BadOperand(K::PatchAdd);
        let id = u8::try_from(ev.c()).ok().filter(|&x| x != 0).ok_or(bad)?;
        let row = usize::from(id - 1);
        if row >= self.patches.len() || !is_free(self.patches_free, row) {
            return Err(bad);
        }
        let (parent, template) = payload
            .get(ev.a as usize..)
            .and_then(patch_from_words)
            .ok_or(bad)?;
        self.patch_hold_save(parent, K::PatchAdd, ev.batch)?;
        self.save_patch(row, ev.batch)?;
        self.save_patch_free(row, ev.batch)?;
        if let Some(p) = self.patches.get_mut(row) {
            *p = Patch {
                parent,
                refs: 0,
                template,
                reserve: [0; 20],
            };
        }
        zone::set_bit(self.patches_free, row, false);
        self.patch_hold_put(parent);
        Ok((ObjRef::NONE, Touched::default()))
    }

    /// Validates and journals `+1` on patch `id` (`0` no-op).
    #[inline(always)]
    pub(super) fn patch_hold_save(&mut self, id: u8, k: K, ev: u16) -> Result<(), EmitError> {
        if id == 0 {
            Ok(())
        } else {
            self.patch_holds_save_cold(&[id], k, ev)
        }
    }

    #[cold]
    #[inline(never)]
    fn patch_holds_save_cold(&mut self, ids: &[u8], k: K, ev: u16) -> Result<(), EmitError> {
        let mut inc = [0u8; MAX_PATCHES];
        for &id in ids {
            if id == 0 {
                continue;
            }
            let row = usize::from(id - 1);
            if row >= self.patches.len() || is_free(self.patches_free, row) {
                return Err(EmitError::BadOperand(k));
            }
            let (cur, add) = (
                self.patches.get(row).map_or(0, |p| p.refs),
                inc.get(row).copied().unwrap_or(0),
            );
            if u16::from(cur) + u16::from(add) + 1 > u16::from(u8::MAX) {
                return Err(cap(1));
            }
            if add == 0 {
                self.save_patch(row, ev)?;
            }
            if let Some(c) = inc.get_mut(row) {
                *c += 1;
            }
        }
        Ok(())
    }

    /// Writes a validated `+1` on patch `id` (`0` no-op).
    #[inline(always)]
    pub(super) fn patch_hold_put(&mut self, id: u8) {
        if id != 0
            && let Some(p) = self.patches.get_mut(usize::from(id - 1))
        {
            p.refs += 1;
        }
    }
}

/// Checks every `PatchAdd` row in a committed batch has at least one holder.
pub(super) fn check_batch_patches<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &[Event],
) -> Result<(), (usize, EmitError)> {
    let r = g.regions();
    for (i, ev) in rows.iter().enumerate() {
        if ev.kind == K::PatchAdd as u8 {
            let row = (ev.c() as usize).saturating_sub(1);
            if !is_free(r.patches_free, row) && r.patches.get(row).is_some_and(|p| p.refs == 0) {
                return Err((i, EmitError::PatchWithoutHolder));
            }
        }
    }
    Ok(())
}

/// Rollback of a `PATCHES` or `PATCHES_FREE` pool record.
pub(super) fn restore<B: MarkOps>(
    r: &mut Regions<'_, B>,
    facets: &mut FacetSet,
    target: u16,
    off: usize,
    p: &[u8],
) -> bool {
    if target == pool::PATCHES {
        match (r.patches.get_mut(off / Patch::SIZE), patch_from_bytes(p)) {
            (Some(x), Some(v)) if off.is_multiple_of(Patch::SIZE) => *x = v,
            _ => return false,
        }
    } else {
        match (r.patches_free.get_mut(off / 4), <[u8; 4]>::try_from(p)) {
            (Some(w), Ok(v)) if off.is_multiple_of(4) => *w = u32::from_le_bytes(v),
            _ => return false,
        }
    }
    *facets |= facet::CHARS_BASE;
    true
}
