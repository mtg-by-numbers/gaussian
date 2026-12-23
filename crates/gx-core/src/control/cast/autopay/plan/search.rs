//! Internal branch-and-bound search over up to [`MAX_CANDS`] candidates.

use gx_prog::spell::{GENERIC, Pips, SNOW};
use gx_state::event::mana as unit;
use gx_state::mutant::limit::{self, Limit};

use super::{Cand, MAX_CANDS, MAX_NODES, MAX_PLANS, TYPE_BITS, Yield, add_cand, sort_by_key};
use crate::mana::{self, Supply};

/// Accumulated admitted-mana upper bounds for a pool or subset.
#[derive(Clone, Copy)]
pub(super) struct Acc {
    units: u16,
    snow: u16,
    by_type: [u16; unit::TYPES],
}

impl Acc {
    const ZERO: Self = Self {
        units: 0,
        snow: 0,
        by_type: [0; unit::TYPES],
    };

    pub(super) fn of_pool(pool: &[u32; unit::CELLS], admit: u128) -> Self {
        let mut a = Self::ZERO;
        for &c in pool {
            a.note_word(unit::key_of(c), unit::count(c), admit);
        }
        a
    }

    fn note_word(&mut self, k: u16, n: u16, admit: u128) {
        let t = usize::from(unit::ty(k));
        if n == 0 || !mana::admits(admit, k) || t >= unit::TYPES {
            return;
        }
        self.units = self.units.saturating_add(n);
        if unit::attr(k) & unit::SNOW != 0 {
            self.snow = self.snow.saturating_add(n);
        }
        if let Some(bt) = self.by_type.get_mut(t) {
            *bt = bt.saturating_add(n);
        }
    }

    fn add(&self, other: &Self) -> Self {
        let mut out = *self;
        out.units = out.units.saturating_add(other.units);
        out.snow = out.snow.saturating_add(other.snow);
        for (dst, &src) in out.by_type.iter_mut().zip(&other.by_type) {
            *dst = dst.saturating_add(src);
        }
        out
    }
}

/// Per-candidate admitted-mana summary for upper-bound pruning.
#[derive(Clone, Copy)]
pub(super) struct Stats {
    pub(super) orig: u8,
    creature: bool,
    useful: u16,
    mana: Acc,
}

impl Stats {
    const ZERO: Self = Self {
        orig: 0,
        creature: false,
        useful: 0,
        mana: Acc::ZERO,
    };

    fn of(cand: &Cand, orig: u8, want_types: u8, admit: u128) -> Self {
        let mut s = Self {
            orig,
            creature: cand.creature,
            ..Self::ZERO
        };
        match cand.yield_ {
            Yield::Fixed { words, len, .. } => {
                for &w in words.iter().take(usize::from(len)) {
                    let k = unit::key_of(w);
                    let n = ((w >> 16) & 0xff) as u16;
                    let t = usize::from(unit::ty(k));
                    s.mana.note_word(k, n, admit);
                    if mana::admits(admit, k) && t < unit::TYPES && want_types & (1 << t) != 0 {
                        s.useful = s.useful.saturating_add(n);
                    }
                }
            }
            Yield::Flex { rest, mask, .. } => {
                let m = mask & TYPE_BITS;
                if mana::admits(admit, rest) && m != 0 {
                    s.mana.units = 1;
                    s.useful = u16::from(m & want_types != 0);
                    s.mana.snow = u16::from(unit::attr(rest) & unit::SNOW != 0);
                    for (t, bt) in s.mana.by_type.iter_mut().enumerate() {
                        *bt = u16::from(m & (1 << t) != 0);
                    }
                }
            }
        }
        s
    }
}

/// Suffix sum and single-candidate maximum for one bounded quantity.
#[derive(Clone, Copy)]
struct Cap {
    sum: u16,
    max: u16,
}

impl Cap {
    const ZERO: Self = Self { sum: 0, max: 0 };

    fn add(&mut self, v: u16) {
        self.sum = self.sum.saturating_add(v);
        self.max = self.max.max(v);
    }

    fn bound(self, rem: u8) -> u16 {
        self.sum.min(self.max.saturating_mul(u16::from(rem)))
    }
}

fn pair_bound(a: Cap, b: Cap, rem: [u8; 2]) -> u16 {
    a.bound(rem[0]).saturating_add(b.bound(rem[1]))
}

/// Suffix upper bounds over one kind (non-creature or creature) in `idx..n`.
#[derive(Clone, Copy)]
struct Bounds {
    count: u8,
    units: Cap,
    useful: Cap,
    snow: Cap,
    by_type: [Cap; unit::TYPES],
}

impl Bounds {
    const ZERO: Self = Self {
        count: 0,
        units: Cap::ZERO,
        useful: Cap::ZERO,
        snow: Cap::ZERO,
        by_type: [Cap::ZERO; unit::TYPES],
    };

    fn include(&mut self, s: &Stats) {
        self.count += 1;
        self.units.add(s.mana.units);
        self.useful.add(s.useful);
        self.snow.add(s.mana.snow);
        for (bt, &v) in self.by_type.iter_mut().zip(&s.mana.by_type) {
            bt.add(v);
        }
    }
}

enum Step {
    Found(u32),
    Miss,
    Budget,
}

/// How one enumerator node ended: the walk goes on, or it stopped.
enum Each {
    More,
    Stop,
}

/// The masks [`Search::all_minimal`] kept, in the order it met them, and how
/// the walk ended.
pub(super) struct Minimals {
    pub(super) masks: [u32; MAX_PLANS],
    pub(super) len: usize,
    /// The [`MAX_NODES`] budget stopped the walk.
    pub(super) budget: bool,
    /// [`MAX_PLANS`] masks were kept and the walk stopped there.
    pub(super) full: bool,
}

impl Minimals {
    const NEW: Self = Self {
        masks: [0; MAX_PLANS],
        len: 0,
        budget: false,
        full: false,
    };

    /// Keeps paying mask `m` unless a kept mask is a subset of it: only
    /// inclusion-minimal subsets are plans of their own (a superset leaves
    /// nothing behind that its subset does not). A subset of `m` is always met
    /// first: the target order visits fewer sources first, then fewer
    /// creatures, so a plan already found is never dropped.
    fn note(&mut self, m: u32) {
        if self.masks.iter().take(self.len).any(|&f| f & m == f) {
            return;
        }
        match self.masks.get_mut(self.len) {
            Some(slot) => {
                *slot = m;
                self.len += 1;
            }
            None => self.full = limit::over(Limit::Plans, true),
        }
    }
}

pub(super) struct Search<'a> {
    pool: &'a [u32; unit::CELLS],
    pips: &'a Pips,
    cands: &'a [Cand],
    admit: u128,
    pub(super) stats: [Stats; MAX_CANDS],
    suf: [[Bounds; 2]; MAX_CANDS + 1],
    total_pips: u16,
    need_snow: u16,
    nodes: u32,
    /// Per sorted index, the bit of its interchangeability class (the bit of
    /// the class's lowest-key member); all zero while [`Search::run`] has not
    /// grouped, which bans nothing.
    class: [u32; MAX_CANDS],
}

/// Whether two candidates are interchangeable for a payment: the same
/// creature flag and the same mana, so one pays wherever the other does. The
/// ability index is not compared: it only names what to activate.
fn same_shape(a: &Cand, b: &Cand) -> bool {
    if a.creature != b.creature {
        return false;
    }
    match (a.yield_, b.yield_) {
        (
            Yield::Fixed { words, len, .. },
            Yield::Fixed {
                words: w2, len: l2, ..
            },
        ) => len == l2 && words == w2,
        (
            Yield::Flex { rest, mask, .. },
            Yield::Flex {
                rest: r2, mask: m2, ..
            },
        ) => rest == r2 && mask == m2,
        _ => false,
    }
}

impl<'a> Search<'a> {
    pub(super) fn new(
        pool: &'a [u32; unit::CELLS],
        pips: &'a Pips,
        cands: &'a [Cand],
        admit: u128,
    ) -> Self {
        let n = cands.len();
        let mut order = [0u8; MAX_CANDS];
        for (i, slot) in order.iter_mut().enumerate().take(n) {
            *slot = i as u8;
        }
        if !cands.is_sorted_by_key(|c| c.key)
            && let Some(slice) = order.get_mut(..n)
        {
            sort_by_key(cands, slice);
        }
        let mut want_types = 0u8;
        let need_snow = u16::from(pips.get(SNOW).copied().unwrap_or(0));
        let mut total_pips =
            u16::from(pips.get(GENERIC).copied().unwrap_or(0)).saturating_add(need_snow);
        for (t, &p) in pips.iter().enumerate().take(unit::TYPES) {
            if p > 0 {
                want_types |= 1 << t;
                total_pips = total_pips.saturating_add(u16::from(p));
            }
        }
        let mut stats = [Stats::ZERO; MAX_CANDS];
        for (dst, &orig) in stats.iter_mut().zip(&order).take(n) {
            if let Some(c) = cands.get(usize::from(orig)) {
                *dst = Stats::of(c, orig, want_types, admit);
            }
        }
        let mut suf = [[Bounds::ZERO; 2]; MAX_CANDS + 1];
        for i in (0..n).rev() {
            let mut cur = suf.get(i + 1).copied().unwrap_or([Bounds::ZERO; 2]);
            if let Some(st) = stats.get(i)
                && let Some(b) = cur.get_mut(usize::from(st.creature))
            {
                b.include(st);
            }
            if let Some(dst) = suf.get_mut(i) {
                *dst = cur;
            }
        }
        Self {
            pool,
            pips,
            cands,
            admit,
            stats,
            suf,
            total_pips,
            need_snow,
            nodes: 0,
            class: [0; MAX_CANDS],
        }
    }

    /// Groups the candidates into interchangeability classes ([`same_shape`]).
    ///
    /// Rank rule 3 compares ascending key lists, so among interchangeable
    /// candidates a best set always holds the lowest keys: swapping a chosen
    /// member for an unchosen lower one pays the same with the same counts and
    /// a lower key list. [`Search::dfs`] therefore takes each class as a
    /// prefix of its members in key order (once it leaves one out, it leaves
    /// out the rest), which is choosing a count per class. The leaves kept are
    /// a subset of the full walk's, met in the same order, and the full walk's
    /// first paying leaf is among them, so the set found is the same; only the
    /// nodes spent fall.
    fn group(&mut self) {
        let n = self.cands.len();
        let mut leaders = [0u8; MAX_CANDS];
        let mut nl = 0usize;
        for i in 0..n {
            let Some(ci) = self.cand_at(i) else {
                continue;
            };
            let mut bit = 1u32 << i;
            for &l in leaders.iter().take(nl) {
                if let Some(cl) = self.cand_at(usize::from(l))
                    && same_shape(ci, cl)
                {
                    bit = 1u32 << l;
                    break;
                }
            }
            if bit == 1u32 << i
                && let Some(dst) = leaders.get_mut(nl)
            {
                *dst = i as u8;
                nl += 1;
            }
            if let Some(dst) = self.class.get_mut(i) {
                *dst = bit;
            }
        }
    }

    /// The candidate at sorted index `i`.
    fn cand_at(&self, i: usize) -> Option<&'a Cand> {
        let st = self.stats.get(i)?;
        self.cands.get(usize::from(st.orig))
    }

    fn group_can_pay(&self, include_creatures: bool) -> bool {
        let mut s = Supply::of(*self.pool);
        let mut exact = true;
        for st in self.stats.iter().take(self.cands.len()) {
            if (include_creatures || !st.creature)
                && let Some(c) = self.cands.get(usize::from(st.orig))
            {
                exact &= add_cand(&mut s, c);
            }
        }
        !exact || mana::pays(&s, self.pips, self.admit)
    }

    fn feasible(&self, cur: &Acc, idx: usize, rem: [u8; 2]) -> bool {
        let Some(&[b0, b1]) = self.suf.get(idx) else {
            return false;
        };
        if rem[0] > b0.count || rem[1] > b1.count {
            return false;
        }
        if cur
            .units
            .saturating_add(pair_bound(b0.units, b1.units, rem))
            < self.total_pips
        {
            return false;
        }
        if self.need_snow > 0
            && cur.snow.saturating_add(pair_bound(b0.snow, b1.snow, rem)) < self.need_snow
        {
            return false;
        }
        self.types_feasible(cur, (&b0, &b1), rem)
    }

    fn types_feasible(&self, cur: &Acc, (b0, b1): (&Bounds, &Bounds), rem: [u8; 2]) -> bool {
        let mut deficit = 0u16;
        for (t, &need_u8) in self.pips.iter().enumerate().take(unit::TYPES) {
            if need_u8 == 0 {
                continue;
            }
            let need = u16::from(need_u8);
            let have = cur.by_type.get(t).copied().unwrap_or(0);
            let c0 = b0.by_type.get(t).copied().unwrap_or(Cap::ZERO);
            let c1 = b1.by_type.get(t).copied().unwrap_or(Cap::ZERO);
            if have.saturating_add(pair_bound(c0, c1, rem)) < need {
                return false;
            }
            deficit = deficit.saturating_add(need.saturating_sub(have));
        }
        deficit <= pair_bound(b0.useful, b1.useful, rem)
    }

    fn pays_mask(&self, mut mask: u32) -> bool {
        let mut s = Supply::of(*self.pool);
        while mask != 0 {
            let i = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            if let Some(st) = self.stats.get(i)
                && let Some(c) = self.cands.get(usize::from(st.orig))
            {
                let _ = add_cand(&mut s, c);
            }
        }
        mana::pays(&s, self.pips, self.admit)
    }

    /// `banned` holds the class bits of classes a member was left out of:
    /// their later members are skipped without a node ([`Search::group`]).
    fn dfs(&mut self, mut idx: usize, rem: [u8; 2], mask: u32, cur: Acc, banned: u32) -> Step {
        while idx < self.cands.len() && banned & self.class.get(idx).copied().unwrap_or(0) != 0 {
            idx += 1;
        }
        if limit::over(Limit::Nodes, self.nodes >= MAX_NODES) {
            return Step::Budget;
        }
        self.nodes += 1;
        if !self.feasible(&cur, idx, rem) {
            return Step::Miss;
        }
        if rem == [0, 0] {
            return if self.pays_mask(mask) {
                Step::Found(mask)
            } else {
                Step::Miss
            };
        }
        let Some(st) = self.stats.get(idx).copied() else {
            return Step::Miss;
        };
        let ci = usize::from(st.creature);
        if rem.get(ci).copied().unwrap_or(0) > 0 {
            let mut next_rem = rem;
            if let Some(r) = next_rem.get_mut(ci) {
                *r -= 1;
            }
            let next = cur.add(&st.mana);
            match self.dfs(idx + 1, next_rem, mask | (1u32 << idx), next, banned) {
                Step::Miss => {}
                done => return done,
            }
        }
        let left_out = banned | self.class.get(idx).copied().unwrap_or(0);
        self.dfs(idx + 1, rem, mask, cur, left_out)
    }

    /// Nodes visited so far (a caller of [`Search::all_minimal`] reports it).
    pub(super) const fn nodes(&self) -> u32 {
        self.nodes
    }

    /// Every inclusion-minimal paying subset of the candidates, up to
    /// [`MAX_PLANS`] masks and [`MAX_NODES`] nodes, walking the same targets in
    /// the same order as [`Search::run`]. `None` when no subset pays.
    pub(super) fn all_minimal(&mut self, pool_acc: Acc) -> Option<Minimals> {
        if !self.group_can_pay(true) {
            return None;
        }
        let n = self.cands.len() as u8;
        let nc = self.suf.first().map_or(0, |b| b[0].count);
        let cr = self.suf.first().map_or(0, |b| b[1].count);
        let mut out = Minimals::NEW;
        'targets: for target_c in 0..=cr {
            if target_c == 0 && cr > 0 && !self.group_can_pay(false) {
                continue;
            }
            for target_k in target_c.max(1)..=n {
                let target_nc = target_k - target_c;
                if target_nc > nc {
                    continue;
                }
                let rem = [target_nc, target_c];
                if !self.feasible(&pool_acc, 0, rem) {
                    continue;
                }
                if let Each::Stop = self.dfs_all(0, rem, 0, pool_acc, &mut out) {
                    break 'targets;
                }
            }
        }
        Some(out)
    }

    /// [`Search::dfs`] for every paying leaf instead of the first: a paying
    /// leaf is noted and the walk goes on ([`Each::More`]), so the masks come
    /// out in target order.
    fn dfs_all(
        &mut self,
        idx: usize,
        rem: [u8; 2],
        mask: u32,
        cur: Acc,
        out: &mut Minimals,
    ) -> Each {
        if limit::over(Limit::Nodes, self.nodes >= MAX_NODES) {
            out.budget = true;
            return Each::Stop;
        }
        self.nodes += 1;
        if !self.feasible(&cur, idx, rem) {
            return Each::More;
        }
        if rem == [0, 0] {
            if self.pays_mask(mask) {
                out.note(mask);
            }
            return if out.full { Each::Stop } else { Each::More };
        }
        let Some(st) = self.stats.get(idx).copied() else {
            return Each::More;
        };
        let ci = usize::from(st.creature);
        if rem.get(ci).copied().unwrap_or(0) > 0 {
            let mut next_rem = rem;
            if let Some(r) = next_rem.get_mut(ci) {
                *r -= 1;
            }
            if let Each::Stop = self.dfs_all(
                idx + 1,
                next_rem,
                mask | (1u32 << idx),
                cur.add(&st.mana),
                out,
            ) {
                return Each::Stop;
            }
        }
        self.dfs_all(idx + 1, rem, mask, cur, out)
    }

    /// The canonical set's sorted-index mask and size, walking interchangeable
    /// candidates as classes ([`Search::group`]); `None` when no subset pays
    /// or the [`MAX_NODES`] budget runs out.
    pub(super) fn run(&mut self, pool_acc: Acc) -> Option<(u32, usize)> {
        self.run_with(pool_acc, true)
    }

    /// [`Search::run`], grouping interchangeable candidates only when `group`
    /// (the ungrouped walk is the reference the tests compare against).
    pub(super) fn run_with(&mut self, pool_acc: Acc, group: bool) -> Option<(u32, usize)> {
        if !self.group_can_pay(true) {
            return None;
        }
        if group {
            self.group();
        }
        let n = self.cands.len() as u8;
        let nc = self.suf.first().map_or(0, |b| b[0].count);
        let cr = self.suf.first().map_or(0, |b| b[1].count);
        for target_c in 0..=cr {
            if target_c == 0 && cr > 0 && !self.group_can_pay(false) {
                continue;
            }
            for target_k in target_c.max(1)..=n {
                let target_nc = target_k - target_c;
                if target_nc > nc {
                    continue;
                }
                let rem = [target_nc, target_c];
                if !self.feasible(&pool_acc, 0, rem) {
                    continue;
                }
                match self.dfs(0, rem, 0, pool_acc, 0) {
                    Step::Found(mask) => return Some((mask, usize::from(target_k))),
                    Step::Budget => return None,
                    Step::Miss => {}
                }
            }
        }
        None
    }
}
