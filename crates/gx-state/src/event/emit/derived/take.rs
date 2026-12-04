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

impl DerivedRegions<'_> {
    /// Clears facets `f` on every slot, seats untouched: [`Self::take_slot`]
    /// for each slot the dirty summary names (a slot outside it holds no
    /// facet a view reads; 03 "Incremental behaviour").
    #[inline]
    pub fn take_slots(&mut self, f: FacetSet) {
        if f == 0 {
            return;
        }
        let fresh = self.fresh();
        for k in 0..self.slot_words() {
            let sw = self.summary_word(k);
            if sw == 0 {
                continue;
            }
            let (mut m, mut keep) = (sw, sw);
            // The slots of this word owed to each owed view, written once.
            let mut owed = [0u64; OWED_VIEWS];
            while m != 0 {
                let b = m.trailing_zeros();
                m &= m - 1;
                let i = 64 * k + b as usize;
                let had = self.mask(i);
                let took = had & f;
                if took != 0 {
                    let views = owed.iter_mut().zip(&OWED_READS).zip(&OWED_FRESH);
                    for ((o, reads), bit) in views {
                        let owes = took & reads != 0 && fresh & bit == 0;
                        *o |= u64::from(owes) << b;
                    }
                    if let Some(x) = self.dirty.get_mut(8 * i..8 * i + 8) {
                        x.copy_from_slice(&(had & !f).to_le_bytes());
                    }
                }
                if had & !f & ANY_READ == 0 {
                    keep &= !(1 << b);
                }
            }
            self.owe_word(k, &owed);
            if keep != sw {
                self.set_mark_word(0, k, keep);
                // `chars` reads a subset of what every view reads, so a slot
                // leaving the shared summary leaves its own too (a superset
                // suffices: the `chars` take clears the rest).
                let w = self.chars_summary_word(k) & keep;
                self.set_mark_word(self.chars_at, k, w);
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
        let fresh = self.fresh();
        let (chars_at, shared_at) = (self.chars_at, 0);
        for k in 0..self.slot_words() {
            let chars = self.chars_summary_word(k);
            if chars == 0 {
                continue;
            }
            let shared = self.summary_word(k);
            let (mut m, mut keep, mut shared_keep) = (chars, chars, shared);
            let mut owed = [0u64; OWED_VIEWS];
            while m != 0 {
                let b = m.trailing_zeros();
                m &= m - 1;
                let i = 64 * k + b as usize;
                let had = self.mask(i);
                let took = had & f;
                if took != 0 {
                    let views = owed.iter_mut().zip(&OWED_READS).zip(&OWED_FRESH);
                    for ((o, reads), bit) in views {
                        let owes = took & reads != 0 && fresh & bit == 0;
                        *o |= u64::from(owes) << b;
                    }
                    if let Some(x) = self.dirty.get_mut(8 * i..8 * i + 8) {
                        x.copy_from_slice(&(had & !f).to_le_bytes());
                    }
                }
                if had & !f & CHARS_READS == 0 {
                    keep &= !(1 << b);
                }
                // A slot the walk does not name keeps its shared bit: the
                // shared summary is a superset of this one.
                if had & !f & ANY_READ == 0 {
                    shared_keep &= !(1 << b);
                }
            }
            self.owe_word(k, &owed);
            if keep != chars {
                self.set_mark_word(chars_at, k, keep);
            }
            if shared_keep != shared {
                self.set_mark_word(shared_at, k, shared_keep);
            }
        }
    }

    /// Records the slots of word `k` owed to each owed view.
    #[inline]
    fn owe_word(&mut self, k: usize, owed: &[u64; OWED_VIEWS]) {
        for (which, &o) in owed.iter().enumerate() {
            if o != 0 {
                let at = self.owed_at(which) / 8;
                let w = self.mark_word(at, k);
                self.set_mark_word(at, k, w | o);
            }
        }
    }
}
