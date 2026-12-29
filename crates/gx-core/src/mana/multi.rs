//! `gx-core::mana::multi`: counted multi-unit mana alternative buckets and
//! exact payment solver (CR 601.2g, 106.1, 106.6).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! A source with two or more cost-free mana abilities whose yields are not all
//! one unit of the same restriction class and attributes (for example `{R}{R}`
//! or `{G}{G}`, `{G}` or `{R}{R}`, or differently restricted alternatives)
//! cannot be modeled as a flexible unit: all units of the chosen alternative
//! share one type and restriction class. Identical sources share one counted
//! bucket in [`Multi`]; [`pays_multi`] decides a cost over them with one table
//! over its pips ([`table`]).

use gx_state::event::mana;

mod table;

use super::Supply;
use crate::cost::{PipCost, WidePips};

/// Distinct multi-unit alternative buckets a seat's potential holds.
pub const MULTI: usize = 8;
/// Maximum alternatives per multi-unit bucket.
pub const ALTS: usize = 4;
/// `alt_mask` value of an alternative whose unit pays only a generic pip.
pub const GEN_ONLY: u8 = 0x80;
/// `alt_mask` flag of an alternative whose `alt_amt` units are all of one
/// type, chosen once per source among the mask's type bits ("two mana of any
/// one colour", CR 106.1): never one unit of each.
pub const ONE_TYPE: u8 = 0x40;

/// A seat's multi-unit alternative sources, grouped into counted buckets: each
/// bucket holds `count[b]` identical sources, each of which picks one
/// alternative `j < n_alts[b]` and adds `alt_amt[b][j]` units of mana key
/// `alt_key[b][j]`. Fixed arrays, no allocation (D2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Multi {
    /// Buckets held.
    pub len: u8,
    /// Identical sources in each bucket.
    pub count: [u8; MULTI],
    /// Alternatives in each bucket (`<= ALTS`).
    pub n_alts: [u8; MULTI],
    /// Mana key (restriction class, type, attributes) of each alternative.
    pub alt_key: [[u16; ALTS]; MULTI],
    /// Units added by each alternative.
    pub alt_amt: [[u8; ALTS]; MULTI],
    /// What each alternative's units pay (CR 702.51a, 702.126a): `0` the fixed
    /// `alt_key` mana as always, bits 0-5 one flexible unit of those types
    /// per source (attributes from the key), [`GEN_ONLY`] one unit that pays
    /// only a generic pip (never `{C}`).
    pub alt_mask: [[u8; ALTS]; MULTI],
}

impl Multi {
    /// No multi-unit bucket.
    pub const NONE: Self = Self {
        len: 0,
        count: [0; MULTI],
        n_alts: [0; MULTI],
        alt_key: [[0; ALTS]; MULTI],
        alt_amt: [[0; ALTS]; MULTI],
        alt_mask: [[0; ALTS]; MULTI],
    };

    /// Zeroed literal for [`Supply::of`]: zeroed in place, never copied from a
    /// `.rodata` constant.
    #[inline(always)]
    pub(crate) const fn zeroed() -> Self {
        Self {
            len: 0,
            count: [0; MULTI],
            n_alts: [0; MULTI],
            alt_key: [[0; ALTS]; MULTI],
            alt_amt: [[0; ALTS]; MULTI],
            alt_mask: [[0; ALTS]; MULTI],
        }
    }

    /// Adds one source with alternatives `(keys[j], amts[j])`. Merges into an
    /// equal bucket (`count + 1`, `false` at `u8::MAX`) or opens a new bucket
    /// (`false` when [`MULTI`] buckets exist, `keys.len() > ALTS`, the slice
    /// lengths differ, or `keys` is empty). Alternatives with amount 0 are
    /// dropped.
    pub fn push(&mut self, keys: &[u16], amts: &[u8]) -> bool {
        let zeros = [0u8; ALTS];
        match zeros.get(..keys.len()) {
            Some(masks) => self.push_with(keys, amts, masks),
            None => false,
        }
    }

    /// [`push`](Self::push) with each alternative's `alt_mask` (`masks` is as
    /// long as `keys`); buckets merge only when their masks are equal too.
    pub fn push_with(&mut self, keys: &[u16], amts: &[u8], masks: &[u8]) -> bool {
        if keys.is_empty()
            || keys.len() != amts.len()
            || keys.len() != masks.len()
            || keys.len() > ALTS
        {
            return false;
        }
        let mut k_buf = [0u16; ALTS];
        let mut a_buf = [0u8; ALTS];
        let mut m_buf = [0u8; ALTS];
        let mut n = 0usize;
        for ((&k, &a), &m) in keys.iter().zip(amts).zip(masks) {
            if a == 0 {
                continue;
            }
            if let (Some(dk), Some(da), Some(dm)) =
                (k_buf.get_mut(n), a_buf.get_mut(n), m_buf.get_mut(n))
            {
                *dk = k;
                *da = a;
                *dm = m;
                n += 1;
            }
        }
        if n == 0 {
            return true;
        }
        let nb = usize::from(self.len).min(MULTI);
        for b in 0..nb {
            if self.bucket_eq(b, n, &k_buf, &a_buf, &m_buf) {
                let Some(c) = self.count.get_mut(b) else {
                    return false;
                };
                let Some(next) = c.checked_add(1) else {
                    return false;
                };
                *c = next;
                return true;
            }
        }
        if nb >= MULTI {
            return false;
        }
        if let (Some(c), Some(na), Some(ak), Some(aa), Some(am)) = (
            self.count.get_mut(nb),
            self.n_alts.get_mut(nb),
            self.alt_key.get_mut(nb),
            self.alt_amt.get_mut(nb),
            self.alt_mask.get_mut(nb),
        ) {
            *c = 1;
            *na = n as u8;
            *ak = k_buf;
            *aa = a_buf;
            *am = m_buf;
            self.len = (nb + 1) as u8;
            true
        } else {
            false
        }
    }

    fn bucket_eq(
        &self,
        b: usize,
        n: usize,
        keys: &[u16; ALTS],
        amts: &[u8; ALTS],
        masks: &[u8; ALTS],
    ) -> bool {
        self.n_alts.get(b) == Some(&(n as u8))
            && self.alt_key.get(b).and_then(|s| s.get(..n)) == keys.get(..n)
            && self.alt_amt.get(b).and_then(|s| s.get(..n)) == amts.get(..n)
            && self.alt_mask.get(b).and_then(|s| s.get(..n)) == masks.get(..n)
    }

    /// Takes one source with alternatives `(keys[j], amts[j], masks[j])` out
    /// of its equal bucket: decrements the count, and at 0 removes the bucket
    /// and shifts the later buckets down (order kept). `false`, nothing
    /// changed, when no equal bucket exists.
    pub fn remove_one(&mut self, keys: &[u16], amts: &[u8], masks: &[u8]) -> bool {
        let n = keys.len();
        if n == 0 || n > ALTS || amts.len() != n || masks.len() != n {
            return false;
        }
        let (mut k_buf, mut a_buf, mut m_buf) = ([0u16; ALTS], [0u8; ALTS], [0u8; ALTS]);
        for i in 0..n {
            if let (Some(dk), Some(da), Some(dm)) =
                (k_buf.get_mut(i), a_buf.get_mut(i), m_buf.get_mut(i))
            {
                *dk = keys.get(i).copied().unwrap_or(0);
                *da = amts.get(i).copied().unwrap_or(0);
                *dm = masks.get(i).copied().unwrap_or(0);
            }
        }
        let nb = usize::from(self.len).min(MULTI);
        let Some(b) = (0..nb).find(|&b| self.bucket_eq(b, n, &k_buf, &a_buf, &m_buf)) else {
            return false;
        };
        if let Some(c) = self.count.get_mut(b)
            && *c > 1
        {
            *c -= 1;
            return true;
        }
        self.count.copy_within(b + 1..nb, b);
        self.n_alts.copy_within(b + 1..nb, b);
        self.alt_key.copy_within(b + 1..nb, b);
        self.alt_amt.copy_within(b + 1..nb, b);
        self.alt_mask.copy_within(b + 1..nb, b);
        let last = nb - 1;
        if let (Some(c), Some(na), Some(ak), Some(aa), Some(am)) = (
            self.count.get_mut(last),
            self.n_alts.get_mut(last),
            self.alt_key.get_mut(last),
            self.alt_amt.get_mut(last),
            self.alt_mask.get_mut(last),
        ) {
            (*c, *na, *ak, *aa, *am) = (0, 0, [0; ALTS], [0; ALTS], [0; ALTS]);
        }
        self.len = last as u8;
        true
    }

    /// Upper bound on total units across all multi-unit buckets:
    /// sum over buckets of `count[b] * max(alt_amt[b][..n_alts[b]])`.
    pub(crate) fn units_upper(&self) -> u32 {
        let nb = usize::from(self.len).min(MULTI);
        let mut total = 0u32;
        for b in 0..nb {
            let cnt = u32::from(self.count.get(b).copied().unwrap_or(0));
            let m = usize::from(self.n_alts.get(b).copied().unwrap_or(0)).min(ALTS);
            let max_amt = self
                .alt_amt
                .get(b)
                .and_then(|a| a.get(..m))
                .and_then(|s| s.iter().copied().max())
                .unwrap_or(0);
            total = total.saturating_add(cnt.saturating_mul(u32::from(max_amt)));
        }
        total
    }
}

/// First split of `count` sources across `m` alternatives in lexicographic
/// order: `[0, ..., 0, count]` (or all zeros when `m == 0`).
fn init_split(split: &mut [usize; ALTS], m: usize, count: usize) {
    *split = [0; ALTS];
    if let Some(last) = m.checked_sub(1).and_then(|i| split.get_mut(i)) {
        *last = count;
    }
}

/// Advances `split[..m]` to the next composition of the same sum in
/// lexicographic order; returns `false` after the last composition.
fn next_split(split: &mut [usize; ALTS], m: usize) -> bool {
    if m <= 1 {
        return false;
    }
    let last = m - 1;
    let mut rem = split.get(last).copied().unwrap_or(0);
    if let Some(slot) = split.get_mut(last) {
        *slot = 0;
    }
    for i in (0..last).rev() {
        if rem > 0 {
            if let Some(slot) = split.get_mut(i) {
                *slot += 1;
            }
            if let Some(slot) = split.get_mut(last) {
                *slot = rem - 1;
            }
            return true;
        }
        if let Some(slot) = split.get_mut(i) {
            rem += *slot;
            *slot = 0;
        }
    }
    false
}

/// Merges `amount` units of `key` into `cells`, splitting amounts over 255
/// across [`super::merge`] calls.
fn merge_amount(cells: &mut [u32; mana::CELLS], key: u16, mut amount: u32) {
    while amount > 0 {
        let chunk = amount.min(255);
        super::merge(cells, mana::word(key, chunk as u8));
        amount -= chunk;
    }
}

/// Tests whether one complete assignment `splits[..nb]` pays `pips` under
/// `admit`, using `s.cells` plus the chosen multi yields and `s.flex`.
fn choice_pays(
    s: &Supply,
    splits: &[[usize; ALTS]; MULTI],
    nb: usize,
    pips: &WidePips,
    admit: u128,
) -> bool {
    // CR 106.6: mana the payment does not admit pays nothing, so it takes no
    // cell: `merge` drops a 13th key, and unadmitted keys must not crowd out
    // an admitted multi-unit yield.
    let mut cells = s.cells;
    for c in &mut cells {
        if mana::count(*c) > 0 && !super::admits(admit, mana::key_of(*c)) {
            *c = 0;
        }
    }
    // Tap-pay alternatives (CR 702.51a, 702.126a): flexible units join a local
    // `Flex`; generic-only units shave generic pips off a local cost.
    let mut flex = s.flex;
    let mut left = *pips;
    // One-type alternatives, each source's type picked below (CR 106.1).
    let mut one = [OneType::default(); MULTI * ALTS];
    let mut one_n = 0;
    for b in 0..nb {
        let m = usize::from(s.multi.n_alts.get(b).copied().unwrap_or(0)).min(ALTS);
        let (Some(split), Some(keys), Some(amts), Some(masks)) = (
            splits.get(b),
            s.multi.alt_key.get(b),
            s.multi.alt_amt.get(b),
            s.multi.alt_mask.get(b),
        ) else {
            continue;
        };
        for j in 0..m {
            let k = split.get(j).copied().unwrap_or(0);
            let amt = amts.get(j).copied().unwrap_or(0);
            if k == 0 || amt == 0 {
                continue;
            }
            let key = keys.get(j).copied().unwrap_or(0);
            match masks.get(j).copied().unwrap_or(0) {
                0 => {
                    if super::admits(admit, key) {
                        merge_amount(&mut cells, key, (k as u32).saturating_mul(u32::from(amt)));
                    }
                }
                GEN_ONLY => {
                    let take =
                        u32::from(left.generic).min((k as u32).saturating_mul(u32::from(amt)));
                    left.generic -= take as u16;
                }
                mask if mask & ONE_TYPE != 0 => {
                    let Some(o) = one.get_mut(one_n) else {
                        return false;
                    };
                    *o = OneType {
                        key,
                        mask: mask & super::TYPE_BITS,
                        amt,
                        left: u8::try_from(k).unwrap_or(u8::MAX),
                    };
                    one_n += 1;
                }
                mask => {
                    for _ in 0..k.saturating_mul(usize::from(amt)) {
                        if !flex.push_counted(key, mask) {
                            return false;
                        }
                    }
                }
            }
        }
    }
    let mut leaf = |cells: &[u32; mana::CELLS]| {
        if flex.len == 0 {
            super::pays_cells(cells, &left, admit)
        } else {
            let mut sup = Supply::of(*cells);
            sup.flex = flex;
            super::plan_flex(&sup, &left, admit).is_some()
        }
    };
    if one_n == 0 {
        return leaf(&cells);
    }
    let Some(one) = one.get_mut(..one_n) else {
        return false;
    };
    pick_types(&cells, one, 0, 0, admit, &mut leaf)
}

/// One [`ONE_TYPE`] alternative in a choice: its key, its type bits, the units
/// each source adds and the sources still to pick a type for.
#[derive(Clone, Copy, Default)]
struct OneType {
    key: u16,
    mask: u8,
    amt: u8,
    left: u8,
}

/// Whether some type for each source of the [`ONE_TYPE`] alternatives in
/// `one[i..]`, every source adding all its units of that one type (CR 106.1),
/// lets `leaf` pay. Sources of one alternative pick types in non-decreasing
/// order from `lo`, so each multiset of picks is tried once.
fn pick_types(
    cells: &[u32; mana::CELLS],
    one: &mut [OneType],
    i: usize,
    lo: u8,
    admit: u128,
    leaf: &mut dyn FnMut(&[u32; mana::CELLS]) -> bool,
) -> bool {
    let Some(&o) = one.get(i) else {
        return leaf(cells);
    };
    if o.left == 0 {
        return pick_types(cells, one, i + 1, 0, admit, leaf);
    }
    for t in lo..mana::TYPES as u8 {
        if (o.mask >> t) & 1 == 0 {
            continue;
        }
        let key = (o.key & !0x0f00) | u16::from(t) << 8;
        let mut next = *cells;
        if super::admits(admit, key) {
            merge_amount(&mut next, key, u32::from(o.amt));
        }
        if let Some(e) = one.get_mut(i) {
            e.left -= 1;
        }
        let pays = pick_types(&next, one, i, t, admit, leaf);
        if let Some(e) = one.get_mut(i) {
            e.left += 1;
        }
        if pays {
            return true;
        }
    }
    false
}

/// Every non-empty set of the demand groups `pips` has pips in, a bit per group:
/// the submasks of the demanded groups, so a cost of `k` kinds of pip has
/// `2^k - 1` sets, however many kinds there are.
fn demand_sets(pips: &WidePips) -> impl Iterator<Item = u32> {
    let all = (0..super::GROUPS)
        .filter(|&g| pips.count(super::pip_of(g)) != 0)
        .fold(0u32, |m, g| m | 1 << g);
    let first = (all != 0).then_some(all);
    core::iter::successors(first, move |&set| Some((set - 1) & all).filter(|&s| s != 0))
}

/// Necessary condition of payability: for every non-empty SET of demand groups
/// (a type, `{S}`, generic), the admitted units that could pay at least one of
/// the set's pips, counting each bucket at its best alternative for the set,
/// cover the set's pips. It over-counts (a unit may serve several groups, and
/// a bucket's best alternative is counted once per set, not split), so a
/// `false` is exact and a `true` leaves the search to decide (CR 601.2g,
/// 106.6). The singletons are the per-group check; the larger sets catch two
/// groups that only one bucket can pay, which the per-group check lets through
/// (#1615).
///
/// Only sets of groups the cost has pips in are tried ([`demand_sets`]). A
/// group without pips adds nothing to a set's need and can only add to the
/// units that serve it, so a set with such a group refuses only if the same set
/// without it does.
fn within_bounds(s: &Supply, pips: &WidePips, admit: u128) -> bool {
    use super::{G_GENERIC, GROUPS, TYPE_BITS, accepts, admits, pip_of, type_mask};
    let flex_n = usize::from(s.flex.len).min(super::FLEX);
    let nb = usize::from(s.multi.len).min(MULTI);
    for set in demand_sets(pips) {
        let mut need = 0u32;
        for g in 0..GROUPS {
            if (set >> g) & 1 != 0 {
                need = need.saturating_add(u32::from(pips.count(pip_of(g))));
            }
        }
        // Whether a unit of `key` and type `mask` pays at least one group of
        // the set: the cells, flex entries and alternatives this counts.
        let serves =
            |key: u16, mask: u8| (0..GROUPS).any(|g| (set >> g) & 1 != 0 && accepts(g, key, mask));
        let mut have = 0u32;
        for &c in &s.cells {
            let k = mana::key_of(c);
            if admits(admit, k) && serves(k, type_mask(k)) {
                have = have.saturating_add(u32::from(mana::count(c)));
            }
        }
        for i in 0..flex_n {
            let (Some(&k), Some(&m), Some(&n)) = (
                s.flex.keys.get(i),
                s.flex.masks.get(i),
                s.flex.counts.get(i),
            ) else {
                continue;
            };
            let m = m & TYPE_BITS;
            if m != 0 && admits(admit, k) && serves(k, m) {
                have = have.saturating_add(u32::from(n));
            }
        }
        for b in 0..nb {
            let cnt = u32::from(s.multi.count.get(b).copied().unwrap_or(0));
            let m = usize::from(s.multi.n_alts.get(b).copied().unwrap_or(0)).min(ALTS);
            let best = (0..m)
                .filter_map(|j| {
                    let k = *s.multi.alt_key.get(b)?.get(j)?;
                    let a = *s.multi.alt_amt.get(b)?.get(j)?;
                    let mk = *s.multi.alt_mask.get(b)?.get(j)?;
                    let pays_set = match mk {
                        0 => admits(admit, k) && serves(k, type_mask(k)),
                        GEN_ONLY => (set >> G_GENERIC) & 1 != 0,
                        _ => admits(admit, k) && serves(k, mk & TYPE_BITS),
                    };
                    pays_set.then_some(u32::from(a))
                })
                .max()
                .unwrap_or(0);
            have = have.saturating_add(cnt.saturating_mul(best));
        }
        if have < need {
            return false;
        }
    }
    true
}

/// Exact payment test for a supply that holds multi-unit alternative buckets
/// (CR 601.2g, 106.1): [`within_bounds`] refuses most costs, and the
/// [`table`] decides the rest in work bounded by the cost and the sources.
#[cold]
#[inline(never)]
pub(crate) fn pays_multi(s: &Supply, pips: &impl PipCost, admit: u128) -> bool {
    if super::any::any(admit) {
        let (s, t, admit) = super::any::eased(s, pips, admit);
        return pays_multi(&s, &t, admit);
    }
    let pips = pips.wide();
    let pips_total: u32 =
        pips.typed.iter().map(|&p| u32::from(p)).sum::<u32>() + u32::from(pips.generic);
    if pips_total == 0 {
        return true;
    }
    if s.units() < pips_total || !within_bounds(s, &pips, admit) {
        return false;
    }
    match table::Table::new(&pips) {
        // A wide table is dear: one payment found at once spares it.
        Some(mut t) => (t.wide() && t.greedy(s, admit)) || t.pays(s, admit),
        None => every_choice(s, &pips, admit),
    }
}

/// [`pays_multi`] for a cost past the table's [`table::STATES`] (over twenty
/// typed pips of five types): every split of each bucket's count over its
/// alternatives in lexicographic order, `true` at the first full choice whose
/// merged cells plus `s.flex` pay `pips` under `admit`.
fn every_choice(s: &Supply, pips: &WidePips, admit: u128) -> bool {
    let nb = usize::from(s.multi.len).min(MULTI);
    let mut splits = [[0usize; ALTS]; MULTI];
    for b in 0..nb {
        let m = usize::from(s.multi.n_alts.get(b).copied().unwrap_or(0)).min(ALTS);
        let c = usize::from(s.multi.count.get(b).copied().unwrap_or(0));
        if let Some(sp) = splits.get_mut(b) {
            init_split(sp, m, c);
        }
    }
    loop {
        if choice_pays(s, &splits, nb, pips, admit) {
            return true;
        }
        let mut advanced = false;
        for b in (0..nb).rev() {
            let m = usize::from(s.multi.n_alts.get(b).copied().unwrap_or(0)).min(ALTS);
            let c = usize::from(s.multi.count.get(b).copied().unwrap_or(0));
            if let Some(sp) = splits.get_mut(b) {
                if next_split(sp, m) {
                    advanced = true;
                    break;
                }
                init_split(sp, m, c);
            }
        }
        if !advanced {
            return false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_prog::spell::Pips;

    fn within_bounds(s: &Supply, p: &Pips, a: u128) -> bool {
        super::within_bounds(s, &p.wide(), a)
    }

    const fn key(ty: u8) -> u16 {
        mana::key(0, ty, mana::GENERIC)
    }

    /// #1615: the per-group bound refuses a type no bucket can yield and
    /// accepts one a bucket's best alternative can cover.
    #[test]
    fn the_bound_refuses_a_type_no_alternative_yields() {
        let mut s = Supply::of([0; mana::CELLS]);
        assert!(s.multi.push(&[key(3), key(4)], &[2, 2]));
        let mut pips: Pips = [0; 8];
        pips[1] = 1;
        assert!(!within_bounds(&s, &pips, 0), "no alternative yields type 1");
        pips = [0; 8];
        pips[3] = 2;
        assert!(
            within_bounds(&s, &pips, 0),
            "one bucket yields two of type 3"
        );
        pips[3] = 3;
        assert!(!within_bounds(&s, &pips, 0), "three exceed the best yield");
    }

    /// #1615: two types that only one bucket can pay (it yields U or R, never both) are refused.
    #[test]
    fn the_bound_refuses_types_that_share_one_bucket() {
        let mut s = Supply::of([0; mana::CELLS]);
        assert!(s.multi.push(&[key(1), key(3)], &[2, 2]));
        s.cells[0] = mana::word(key(5), 2);
        let mut pips: Pips = [0; 8];
        pips[1] = 2;
        pips[3] = 2;
        assert!(
            !within_bounds(&s, &pips, 0),
            "one source yields U or R, not both"
        );
        pips[3] = 0;
        assert!(within_bounds(&s, &pips, 0), "U alone is coverable");
    }

    /// The bound as its definition has it: every set of all the groups, also of
    /// those the cost has no pips in.
    fn over_all_sets(s: &Supply, pips: &Pips, admit: u128) -> bool {
        use crate::mana::{G_GENERIC, GROUPS, TYPE_BITS, accepts, admits, pip_of, type_mask};
        (1u32..1 << GROUPS).all(|set| {
            let has = |g: &usize| (set >> g) & 1 != 0;
            let need: u32 = (0..GROUPS)
                .filter(has)
                .map(|g| u32::from(pips.wide().count(pip_of(g))))
                .sum();
            let serves = |k: u16, m: u8| (0..GROUPS).filter(has).any(|g| accepts(g, k, m));
            let cells = s.cells.iter().map(|&c| {
                let k = mana::key_of(c);
                let ok = admits(admit, k) && serves(k, type_mask(k));
                u32::from(ok) * u32::from(mana::count(c))
            });
            let flex = (0..usize::from(s.flex.len)).map(|i| {
                let (k, m) = (s.flex.keys[i], s.flex.masks[i] & TYPE_BITS);
                let ok = m != 0 && admits(admit, k) && serves(k, m);
                u32::from(ok) * u32::from(s.flex.counts[i])
            });
            let multi = (0..usize::from(s.multi.len)).map(|b| {
                let best = (0..usize::from(s.multi.n_alts[b]))
                    .filter(|&j| {
                        let k = s.multi.alt_key[b][j];
                        match s.multi.alt_mask[b][j] {
                            0 => admits(admit, k) && serves(k, type_mask(k)),
                            GEN_ONLY => has(&G_GENERIC),
                            m => admits(admit, k) && serves(k, m & TYPE_BITS),
                        }
                    })
                    .map(|j| u32::from(s.multi.alt_amt[b][j]))
                    .max();
                u32::from(s.multi.count[b]) * best.unwrap_or(0)
            });
            cells.chain(flex).chain(multi).sum::<u32>() >= need
        })
    }

    /// CR 601.2g: leaving out the groups without pips changes no answer, over
    /// random supplies and costs.
    #[test]
    fn the_bound_equals_the_bound_over_all_sets() {
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        let mut draw = move |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 20) % n
        };
        let mut seen = [0u32; 2];
        for _ in 0..4_000 {
            let mut s = Supply::of([0; mana::CELLS]);
            for (i, c) in s.cells.iter_mut().enumerate().take(draw(4) as usize) {
                let attr = if draw(4) == 0 { mana::SNOW } else { 0 } | mana::GENERIC;
                *c = mana::word(mana::key(0, i as u8, attr), 1 + draw(3) as u8);
            }
            for _ in 0..1 + draw(3) {
                let keys = [key(draw(6) as u8), key(draw(6) as u8)];
                let masks = [0, 0, 0x1f, GEN_ONLY].map(|m| if draw(2) == 0 { 0 } else { m });
                let amts = [1 + draw(3) as u8, 1 + draw(3) as u8];
                assert!(s.multi.push_with(&keys, &amts, &masks[2..]));
            }
            for _ in 0..draw(3) {
                assert!(s.flex.push(key(draw(6) as u8), 1 + draw(63) as u8));
            }
            let mut pips: Pips = [0; 8];
            for _ in 0..1 + draw(4) {
                pips[draw(8) as usize] += 1 + draw(2) as u8;
            }
            let got = within_bounds(&s, &pips, 0);
            assert_eq!(got, over_all_sets(&s, &pips, 0), "{pips:?} from {s:?}");
            seen[usize::from(got)] += 1;
        }
        assert!(seen.iter().all(|&n| n > 200), "both answers: {seen:?}");
    }

    /// The work of the bound grows with the kinds of pip in the cost, not with
    /// the kinds there are: {5}{G}{G} has three sets to try, not 255.
    #[test]
    fn the_bound_tries_only_sets_the_cost_names() {
        let sets = |pips: Pips| {
            let mut seen = [false; 256];
            for set in demand_sets(&pips.wide()) {
                assert!(!core::mem::replace(&mut seen[set as usize], true), "twice");
            }
            assert!(!seen[0], "the empty set");
            seen.iter().filter(|&&s| s).count()
        };
        assert_eq!(sets([0, 0, 0, 0, 2, 0, 0, 5]), 3);
        assert_eq!(sets([0, 0, 0, 0, 1, 0, 0, 0]), 1);
        assert_eq!(sets([0; 8]), 0);
        assert_eq!(sets([1; 8]), 255);
    }

    /// CR 106.1: a one-type alternative adds all its units of one type its
    /// source picks; two sources pick two types, never three.
    #[test]
    fn a_one_type_alternative_pays_one_type_per_source() {
        let mut s = Supply::of([0; mana::CELLS]);
        assert!(s.multi.push_with(&[key(0)], &[2], &[0x1f | ONE_TYPE]));
        let mut pips: Pips = [0; 8];
        pips[4] = 2;
        assert!(pays_multi(&s, &pips, 0), "{{G}}{{G}} from one source");
        pips[4] = 1;
        pips[1] = 1;
        assert!(!pays_multi(&s, &pips, 0), "{{G}}{{U}} needs two types");
        assert!(s.multi.push_with(&[key(0)], &[2], &[0x1f | ONE_TYPE]));
        pips[1] = 2;
        pips[4] = 2;
        assert!(pays_multi(&s, &pips, 0), "{{G}}{{G}}{{U}}{{U}} from two");
        pips = [0; 8];
        pips[1] = 1;
        pips[2] = 1;
        pips[4] = 1;
        assert!(!pays_multi(&s, &pips, 0), "three types from two sources");
        pips = [0; 8];
        pips[5] = 1;
        assert!(!pays_multi(&s, &pips, 0), "{{C}} is outside the mask");
    }
}
