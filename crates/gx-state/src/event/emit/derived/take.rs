//! `derived`'s bulk slot takes: the shared dirty summary, and `chars`' own
//! (03 "Incremental behaviour", 06 "The walk over R"). Two functions rather
//! than one flag: the shared set is taken on almost every refresh and must
//! stay small enough to inline, while `chars`' own is taken by a full-R
//! rebuild.
//!
//! Design: [01-store-identity-zones.md](../../../../../docs/hld/01-store-identity-zones.md),
//! "Byte ledger", slot summaries; [06-layers.md](../../../../../docs/hld/06-layers.md),
//! "Incremental behaviour".

use crate::event::facet::FacetSet;

use super::{ANY_READ, CHARS_READS, DerivedRegions, OWED_FRESH, OWED_READS, OWED_VIEWS};

/// Effective owed-view read masks for a bulk take of `f` under `fresh`,
/// omitting view `skip_owed` (the caller's own owed set, if any).
#[inline(always)]
const fn owe_masks(fresh: u32, f: FacetSet, skip_owed: usize) -> (FacetSet, FacetSet, FacetSet) {
    let r0 = if skip_owed != 0 && fresh & OWED_FRESH[0] == 0 {
        f & OWED_READS[0]
    } else {
        0
    };
    let r1 = if skip_owed != 1 && fresh & OWED_FRESH[1] == 0 {
        f & OWED_READS[1]
    } else {
        0
    };
    let r2 = if skip_owed != 2 && fresh & OWED_FRESH[2] == 0 {
        f & OWED_READS[2]
    } else {
        0
    };
    (r0, r1, r2)
}

#[inline(always)]
fn or_mark_word(marks: &mut [[u8; 8]], idx: usize, v: u64) {
    if v != 0
        && let Some(w) = marks.get_mut(idx)
    {
        *w = (u64::from_le_bytes(*w) | v).to_le_bytes();
    }
}

#[inline(always)]
fn take_shared_word(
    dirty: &mut [[u8; 8]],
    k: usize,
    (sw, active): (u64, u64),
    f: FacetSet,
    (r0, r1, r2, any_owe): (FacetSet, FacetSet, FacetSet, bool),
) -> (u64, u64, u64, u64) {
    let (mut m, mut keep) = (active, sw);
    let (mut o0, mut o1, mut o2) = (0u64, 0u64, 0u64);
    while m != 0 {
        let b = m.trailing_zeros();
        let bit = 1u64 << b;
        m ^= bit;
        let Some(cell) = dirty.get_mut(64 * k + b as usize) else {
            break;
        };
        let had = u64::from_le_bytes(*cell);
        let took = had & f;
        let left = had & !f;
        if took != 0 {
            *cell = left.to_le_bytes();
            if any_owe {
                o0 |= u64::from(took & r0 != 0) << b;
                o1 |= u64::from(took & r1 != 0) << b;
                o2 |= u64::from(took & r2 != 0) << b;
            }
        }
        if left & ANY_READ == 0 {
            keep ^= bit;
        }
    }
    (keep, o0, o1, o2)
}

#[inline(always)]
fn take_chars_word(
    dirty: &mut [[u8; 8]],
    k: usize,
    (chars, shared): (u64, u64),
    f: FacetSet,
    (r0, r1, r2, any_owe): (FacetSet, FacetSet, FacetSet, bool),
) -> (u64, u64, u64, u64, u64) {
    let (mut m, mut keep, mut shared_keep) = (chars, chars, shared);
    let (mut o0, mut o1, mut o2) = (0u64, 0u64, 0u64);
    while m != 0 {
        let b = m.trailing_zeros();
        let bit = 1u64 << b;
        m ^= bit;
        let Some(cell) = dirty.get_mut(64 * k + b as usize) else {
            break;
        };
        let had = u64::from_le_bytes(*cell);
        let took = had & f;
        let left = had & !f;
        if took != 0 {
            *cell = left.to_le_bytes();
            if any_owe {
                o0 |= u64::from(took & r0 != 0) << b;
                o1 |= u64::from(took & r1 != 0) << b;
                o2 |= u64::from(took & r2 != 0) << b;
            }
        }
        if left & CHARS_READS == 0 {
            keep ^= bit;
        }
        // A slot the walk does not name keeps its shared bit: the shared
        // summary is a superset of this one.
        if left & ANY_READ == 0 {
            shared_keep &= !bit;
        }
    }
    (keep, shared_keep, o0, o1, o2)
}

impl DerivedRegions<'_> {
    /// Clears facets `f` on every slot, seats untouched: [`Self::take_slot`]
    /// for each slot the dirty summary names (a slot outside it holds no
    /// facet a view reads; 03 "Incremental behaviour").
    #[inline]
    pub fn take_slots(&mut self, f: FacetSet) {
        self.take_slots_for(f, OWED_VIEWS);
    }

    /// [`Self::take_slots`], omitting owed view `skip_owed` (the caller's own
    /// owed set, cleared right after the refresh).
    #[inline]
    pub fn take_slots_for(&mut self, f: FacetSet, skip_owed: usize) {
        if f == 0 {
            return;
        }
        debug_assert!(self.s.is_multiple_of(64) && self.chars_at.is_multiple_of(8));
        let (r0, r1, r2) = owe_masks(self.fresh(), f, skip_owed);
        let any_owe = (r0 | r1 | r2) != 0;
        let words = self.slot_words();
        let (stride_w, chars_w) = (self.s / 64, self.chars_at / 8);
        let dirty = self.dirty.as_chunks_mut::<8>().0;
        let marks = self.marks.as_chunks_mut::<8>().0;
        for k in 0..words {
            let sw = marks.get(k).map_or(0, |w| u64::from_le_bytes(*w));
            if sw == 0 {
                continue;
            }
            let (keep, o0, o1, o2) = take_shared_word(dirty, k, (sw, sw), f, (r0, r1, r2, any_owe));
            if any_owe {
                or_mark_word(marks, 2 * stride_w + k, o0);
                or_mark_word(marks, 3 * stride_w + k, o1);
                or_mark_word(marks, 4 * stride_w + k, o2);
            }
            if keep != sw {
                if let Some(w) = marks.get_mut(k) {
                    *w = keep.to_le_bytes();
                }
                // `chars` reads a subset of what every view reads, so a slot
                // leaving the shared summary leaves its own too (a superset
                // suffices: the `chars` take clears the rest).
                if let Some(w) = marks.get_mut(chars_w + k) {
                    *w = (u64::from_le_bytes(*w) & keep).to_le_bytes();
                }
            }
        }
    }

    /// Clears facets `f` on the slots of word `k` named by `mask`, omitting
    /// owed view `skip_owed`: word-batched form of calling [`Self::take_slot`]
    /// on each set bit of `mask` (writes the summary and owed bitmaps once per
    /// word instead of once per slot).
    #[inline]
    pub fn take_word_for(&mut self, k: usize, mask: u64, f: FacetSet, skip_owed: usize) {
        if f == 0 || mask == 0 {
            return;
        }
        debug_assert!(self.s.is_multiple_of(64) && self.chars_at.is_multiple_of(8));
        let (stride_w, chars_w) = (self.s / 64, self.chars_at / 8);
        let sw = self
            .marks
            .as_chunks::<8>()
            .0
            .get(k)
            .map_or(0, |w| u64::from_le_bytes(*w));
        let active = sw & mask;
        if active == 0 {
            return;
        }
        let (r0, r1, r2) = owe_masks(self.fresh(), f, skip_owed);
        let any_owe = (r0 | r1 | r2) != 0;
        let dirty = self.dirty.as_chunks_mut::<8>().0;
        let marks = self.marks.as_chunks_mut::<8>().0;
        let (keep, o0, o1, o2) = take_shared_word(dirty, k, (sw, active), f, (r0, r1, r2, any_owe));
        if any_owe {
            or_mark_word(marks, 2 * stride_w + k, o0);
            or_mark_word(marks, 3 * stride_w + k, o1);
            or_mark_word(marks, 4 * stride_w + k, o2);
        }
        if keep != sw {
            if let Some(w) = marks.get_mut(k) {
                *w = keep.to_le_bytes();
            }
            if let Some(w) = marks.get_mut(chars_w + k) {
                *w = (u64::from_le_bytes(*w) & keep).to_le_bytes();
            }
        }
    }

    /// [`Self::take_slots`] for `chars`: walks the `chars` dirty summary
    /// instead of the shared one. `chars` takes only facets it reads, so every
    /// slot it could clear is in that set, and the shared set names many more
    /// (the slots other stale views keep a bit in; 06 "Incremental behaviour").
    pub fn take_chars_slots(&mut self, f: FacetSet) {
        if f == 0 {
            return;
        }
        debug_assert!(f & !CHARS_READS == 0, "chars taking a facet it never reads");
        debug_assert!(self.s.is_multiple_of(64) && self.chars_at.is_multiple_of(8));
        let (r0, r1, r2) = owe_masks(self.fresh(), f, OWED_VIEWS);
        let any_owe = (r0 | r1 | r2) != 0;
        let words = self.slot_words();
        let (stride_w, chars_w) = (self.s / 64, self.chars_at / 8);
        let dirty = self.dirty.as_chunks_mut::<8>().0;
        let marks = self.marks.as_chunks_mut::<8>().0;
        for k in 0..words {
            let chars = marks.get(chars_w + k).map_or(0, |w| u64::from_le_bytes(*w));
            if chars == 0 {
                continue;
            }
            let shared = marks.get(k).map_or(0, |w| u64::from_le_bytes(*w));
            let (keep, shared_keep, o0, o1, o2) =
                take_chars_word(dirty, k, (chars, shared), f, (r0, r1, r2, any_owe));
            if any_owe {
                or_mark_word(marks, 2 * stride_w + k, o0);
                or_mark_word(marks, 3 * stride_w + k, o1);
                or_mark_word(marks, 4 * stride_w + k, o2);
            }
            if keep != chars
                && let Some(w) = marks.get_mut(chars_w + k)
            {
                *w = keep.to_le_bytes();
            }
            if shared_keep != shared
                && let Some(w) = marks.get_mut(k)
            {
                *w = shared_keep.to_le_bytes();
            }
        }
    }
}
