//! `gx-view::chars::scope::filtered`: the members of R a filtered static scope
//! passes (CR 611.3a), the battlefield's or, when the program filter names the
//! stack or a graveyard, those zones' too (design: 06-layers.md).

use super::{Walk, reaches_zones, word_mask, word_range};
use crate::ce::part::Part;
use crate::derive;
use gx_prog::filter as pf;
use gx_state::store::d06_layers::CeEntry;

impl Walk<'_, '_> {
    /// A filtered scope (CR 611.3a) passes only battlefield objects: the
    /// walked zone is the slot's (layer 0) and no layer moves it, so only R's
    /// battlefield members are tested, a word at a time. Debug builds check
    /// that no slot of R off the battlefield segment would have passed.
    pub(super) fn filtered(
        &self,
        e: &CeEntry,
        p: &Part,
        (pf, you): (Option<&pf::Filter>, u8),
        r: &[u32],
        out: &mut [u32],
    ) {
        let named = reaches_zones(pf);
        #[cfg(debug_assertions)]
        if !pf.is_some_and(|f| f.reads_zone()) {
            for o in derive::members(r).filter(|&o| !derive::has(&self.bf, o)) {
                debug_assert!(
                    !self.scoped(e, p, pf, you, o),
                    "slot {o} passes a filtered scope off the battlefield segment"
                );
            }
        }
        for (k, (&rw, &bw)) in r.iter().zip(self.bf.iter()).enumerate() {
            let mut m = rw & if named { u32::MAX } else { bw };
            while m != 0 {
                let o = 32 * k + m.trailing_zeros() as usize;
                m &= m - 1;
                if self.scoped(e, p, pf, you, o) {
                    derive::put(out, o, true);
                }
            }
        }
    }

    /// Windowed form of [`Self::filtered`]: tests only R's battlefield members
    /// inside slot window `win`.
    pub(super) fn filtered_in(
        &self,
        e: &CeEntry,
        p: &Part,
        (pf, you): (Option<&pf::Filter>, u8),
        r: &[u32],
        win: (usize, usize),
        out: &mut [u32],
    ) {
        let (lo_w, hi_w) = word_range(win, self.words);
        let named = reaches_zones(pf);
        for k in lo_w..hi_w {
            let (Some(&rw), Some(&bw)) = (r.get(k), self.bf.get(k)) else {
                break;
            };
            let mut m = rw & if named { u32::MAX } else { bw } & word_mask(k, win);
            while m != 0 {
                let o = 32 * k + m.trailing_zeros() as usize;
                m &= m - 1;
                if self.scoped(e, p, pf, you, o) {
                    derive::put(out, o, true);
                }
            }
        }
    }
}
