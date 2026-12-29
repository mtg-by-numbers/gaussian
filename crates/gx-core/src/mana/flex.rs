//! `gx-core::mana::flex`: a seat's flexible mana units, grouped into
//! `(key, mask)` buckets (CR 106.1, 106.6; 05 "Mana potential").
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! A source with two or more cost-free mana abilities, each adding one unit
//! under one restriction class and attribute set, is one unit that pays as any
//! of their types; a source admitted under several classes is one unit per
//! class. Buckets are fixed arrays, no allocation (D2).

use gx_state::event::mana;

/// Distinct `(key, mask)` flexible buckets one seat's potential holds
/// (05 "Mana potential"): a source with two or more cost-free mana abilities,
/// each adding one unit, is one unit per restriction class it adds them under,
/// and a unit pays as any of its mask's types. Identical `(key, mask)` units
/// share one bucket with a count up to `u8::MAX`. Past this many distinct
/// buckets (or past 255 units in one bucket), a source counts by its first
/// ability and the environment's `mana_approx` counts it.
pub const FLEX: usize = 40;
/// Valid mana-type bits in a flexible unit's mask (one per mana type).
pub(super) const TYPE_BITS: u8 = (1 << mana::TYPES) - 1;

/// Mask flag of a bucket of tap-pay units (convoke, improvise): a creature or
/// artifact tapped pays the spell's own cost and never a mana ability's cost
/// (CR 702.51a, 702.126a, 601.2g). Only [`Flex::push_tap`] sets it; every
/// reader of the types masks with [`TYPE_BITS`], which drops it.
pub(crate) const TAP: u8 = 0x40;

/// A seat's flexible units, grouped into distinct `(key, mask)` buckets (05
/// "Mana potential"): per bucket, its key (the restriction class and
/// attributes; the type nibble is unused), its type mask (bit t: it can be
/// type t), and how many units share that bucket. Fixed arrays, no
/// allocation (D2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flex {
    /// Buckets held.
    pub len: u8,
    /// Each bucket's key.
    pub keys: [u16; FLEX],
    /// Each bucket's type mask (only mana-type bits are kept).
    pub masks: [u8; FLEX],
    /// Units held in each bucket.
    pub counts: [u8; FLEX],
}

impl Flex {
    /// No unit.
    pub const NONE: Self = Self {
        len: 0,
        keys: [0; FLEX],
        masks: [0; FLEX],
        counts: [0; FLEX],
    };

    /// Adds an unmerged unit of `key` (count 1) that can be any mana type in
    /// `mask` (only type bits are kept; a mask with no type bit adds nothing
    /// and returns `true`, CR 106.5). Returns `false`, and adds nothing, when
    /// [`FLEX`] buckets are held. Automatic payment keeps this unmerged form
    /// so each bucket index maps one-to-one to a source.
    pub fn push(&mut self, key: u16, mask: u8) -> bool {
        let mask = mask & TYPE_BITS;
        if mask == 0 {
            return true;
        }
        let i = usize::from(self.len);
        match (
            self.keys.get_mut(i),
            self.masks.get_mut(i),
            self.counts.get_mut(i),
        ) {
            (Some(k), Some(m), Some(c)) => {
                *k = key | u16::from(mana::NO_TYPE) << 8;
                *m = mask;
                *c = 1;
                self.len += 1;
                true
            }
            _ => false,
        }
    }

    /// Adds one unit of `key` that can be any mana type in `mask`, merging
    /// into an existing bucket with the same stored key (`key | NO_TYPE << 8`)
    /// and masked `mask` (returning `false` at `u8::MAX`), or opening a new
    /// bucket of count 1 via [`push`](Self::push). A mask with no type bit
    /// adds nothing and returns `true` (CR 106.5).
    pub fn push_counted(&mut self, key: u16, mask: u8) -> bool {
        self.push_counted_at(key, mask).is_some() || mask & TYPE_BITS == 0
    }

    /// [`push_counted`](Self::push_counted), returning the index of the bucket
    /// that took the unit; `None` when it adds none (no type bit in `mask`, no
    /// room, or that bucket at `u8::MAX`).
    fn push_counted_at(&mut self, key: u16, mask: u8) -> Option<u8> {
        let mask = mask & TYPE_BITS;
        if mask == 0 {
            return None;
        }
        let stored = key | u16::from(mana::NO_TYPE) << 8;
        if let Some(i) = self.bucket_of(stored, mask) {
            let c = self.counts.get_mut(i)?;
            *c = c.checked_add(1)?;
            return Some(i as u8);
        }
        let at = usize::from(self.len);
        if !self.push(key, mask) {
            return None;
        }
        // [`FLEX`] is 40: an index always fits a byte.
        Some(at as u8)
    }

    /// [`push_counted`](Self::push_counted) for a tap-pay unit: its bucket
    /// carries [`TAP`], so no mana ability's cost takes it. Returns `false`,
    /// adding nothing, at `u8::MAX` units or past [`FLEX`] buckets.
    pub(crate) fn push_tap(&mut self, key: u16, mask: u8) -> bool {
        let mask = mask & TYPE_BITS;
        if mask == 0 {
            return true;
        }
        let (stored, tagged) = (key | u16::from(mana::NO_TYPE) << 8, mask | TAP);
        if let Some(i) = self.bucket_of(stored, tagged) {
            return match self.counts.get_mut(i) {
                Some(c) => c.checked_add(1).map(|n| *c = n).is_some(),
                None => false,
            };
        }
        let at = usize::from(self.len);
        if !self.push(key, mask) {
            return false;
        }
        if let Some(m) = self.masks.get_mut(at) {
            *m = tagged;
        }
        true
    }

    /// Puts a bucket of `n` units after those held, its key and mask as they are; no room adds none.
    pub(super) fn put(&mut self, key: u16, mask: u8, n: u8) {
        let i = usize::from(self.len);
        let to = (self.keys.get_mut(i), self.masks.get_mut(i));
        if let ((Some(k), Some(m)), Some(c)) = (to, self.counts.get_mut(i)) {
            (*k, *m, *c) = (key, mask, n);
            self.len += 1;
        }
    }

    /// Adds one counted unit of each `(key, mask)` in `buckets` (one source's
    /// distinct restriction keys), all or nothing: a source never lands
    /// half-counted, and a source with no room (past [`FLEX`] buckets, or a
    /// bucket at `u8::MAX`) adds nothing and returns `false` so its caller
    /// falls back. Callers that must know which bucket took each unit use
    /// [`push_buckets_at`](Self::push_buckets_at).
    pub fn push_buckets(&mut self, buckets: &[(u16, u8)]) -> bool {
        let mut at = [0u8; FLEX];
        self.push_buckets_at(buckets, &mut at)
    }

    /// [`push_buckets`](Self::push_buckets), writing each unit's bucket index
    /// into `at` in `buckets` order.
    pub fn push_buckets_at(&mut self, buckets: &[(u16, u8)], at: &mut [u8]) -> bool {
        let mut slots = [0u8; FLEX];
        let mut opened = 0usize;
        for (i, &(key, mask)) in buckets.iter().take(FLEX).enumerate() {
            let mask = mask & TYPE_BITS;
            if mask == 0 {
                return false;
            }
            let stored = key | u16::from(mana::NO_TYPE) << 8;
            let slot = match self.bucket_of(stored, mask) {
                Some(i) => i,
                None => {
                    // [`push`](Self::push) opens bucket `len + opened`, in order.
                    let n = usize::from(self.len) + opened;
                    if n >= FLEX {
                        return false;
                    }
                    opened += 1;
                    n
                }
            };
            if self.counts.get(slot).copied().unwrap_or(u8::MAX) == u8::MAX {
                return false;
            }
            if let Some(d) = slots.get_mut(i) {
                *d = slot as u8;
            }
        }
        for (i, &(key, mask)) in buckets.iter().take(FLEX).enumerate() {
            let pushed = self.push_counted_at(key, mask).is_some();
            debug_assert!(pushed, "push_buckets_at checked the room first");
            if let Some(d) = at.get_mut(i) {
                *d = slots.get(i).copied().unwrap_or(0);
            }
        }
        true
    }

    /// The bucket holding stored key `stored` and `mask`, when one does.
    fn bucket_of(&self, stored: u16, mask: u8) -> Option<usize> {
        let n = usize::from(self.len).min(FLEX);
        (0..n).find(|&i| self.keys.get(i) == Some(&stored) && self.masks.get(i) == Some(&mask))
    }

    /// Removes one unit from the bucket matching `(key, mask)` (using the same
    /// key and mask normalisation as [`push_counted`](Self::push_counted)),
    /// swap-removing the bucket when its count reaches zero. Returns `false`
    /// when no matching bucket exists.
    pub(crate) fn remove_one(&mut self, key: u16, mask: u8) -> bool {
        let mask = mask & TYPE_BITS;
        if mask == 0 {
            return false;
        }
        let stored = key | u16::from(mana::NO_TYPE) << 8;
        let n = usize::from(self.len).min(FLEX);
        let Some(pos) =
            (0..n).find(|&i| self.keys.get(i) == Some(&stored) && self.masks.get(i) == Some(&mask))
        else {
            return false;
        };
        if let Some(c) = self.counts.get_mut(pos)
            && *c > 1
        {
            *c -= 1;
            return true;
        }
        let last = n - 1;
        if pos != last
            && let (Some(&k), Some(&m), Some(&cnt)) = (
                self.keys.get(last),
                self.masks.get(last),
                self.counts.get(last),
            )
            && let (Some(dk), Some(dm), Some(dc)) = (
                self.keys.get_mut(pos),
                self.masks.get_mut(pos),
                self.counts.get_mut(pos),
            )
        {
            *dk = k;
            *dm = m;
            *dc = cnt;
        }
        self.len = last as u8;
        true
    }
}

use crate::cost::{PipCost, WidePips};

/// Cold [`super::plan`] path for `generic > u8::MAX` (CR 107.3a).
#[cold]
pub(super) fn plan_wide(c: &[u32; 12], p: &impl PipCost, a: u128) -> Option<[u16; 12]> {
    let (t, a) = super::any::plain(p, a);
    let mut m = super::Match::of(c, a);
    m.fill_wide(&t).then(|| m.spent())
}

impl<const N: usize> super::Match<N> {
    /// Matches every pip of `p`, taking the byte-lane path when `generic <= 255`.
    #[inline(always)]
    pub(super) fn fill_cost(&mut self, p: &impl PipCost) -> bool {
        match p.as_pips() {
            Some(q) => self.fill(&q),
            None => self.fill_wide(&p.wide()),
        }
    }

    /// Bulk-allocating [`super::Match::fill`] for `generic > u8::MAX` (CR 107.3a).
    #[cold]
    pub(super) fn fill_wide(&mut self, pips: &WidePips) -> bool {
        for g in 0..super::GROUPS {
            let mut need = pips.count(super::pip_of(g));
            while need > 0 {
                if let Some(c) = self.direct(g) {
                    let k = need.min(self.free(c));
                    if let Some(l) = self.left.get_mut(c) {
                        *l -= k;
                    }
                    if let Some(t) = self.take.get_mut(g).and_then(|t| t.get_mut(c)) {
                        *t += k;
                    }
                    need -= k;
                } else if self.augment_path(g) {
                    need -= 1;
                } else {
                    return false;
                }
            }
        }
        true
    }
}
