//! `gx-core::mana::multi::table`: the exact payment test over multi-unit
//! alternative buckets, as one table over the cost (CR 601.2g, 106.1, 106.6).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! Trying every choice of every source grows with the product of the buckets'
//! choices (#4205). What a later source can still do depends only on which
//! typed and `{S}` pips are paid and how much generic is, and more generic is
//! never worse. So the table holds, for each number of pips of each typed and
//! `{S}` group paid, the most generic pips the sources so far can pay beside
//! them, and each source updates it once. The work is the sources times the
//! states times one source's choices, whatever the board. Fixed arrays, no
//! allocation (D2).

use gx_state::event::mana;

use super::super::{
    FLEX, G_GENERIC, GROUPS, Supply, TYPE_BITS, accepts, admits, pip_of, type_mask,
};
use super::{ALTS, GEN_ONLY, MULTI, ONE_TYPE};
use crate::cost::WidePips;

/// States the table holds: the product over the typed and `{S}` groups of
/// `pips + 1`. Four pips of each of five types are 3,125.
pub(super) const STATES: usize = 4096;

/// What one source may add: `amt` units, each paying one pip of any group in
/// the bit set `groups` (only groups the cost names).
#[derive(Clone, Copy, Default)]
struct Yield {
    amt: u16,
    groups: u8,
}

impl Yield {
    /// Whether `self` pays everything `o` pays.
    const fn covers(self, o: Self) -> bool {
        self.amt >= o.amt && self.groups & o.groups == o.groups
    }
}

/// One source's choices, none paying only what another one pays.
#[derive(Default)]
struct Choices {
    of: [Yield; ALTS * mana::TYPES],
    len: usize,
}

impl Choices {
    /// Adds `y` unless a held choice covers it; drops those it covers.
    fn push(&mut self, y: Yield) {
        let held = self.of.iter().take(self.len);
        if y.amt == 0 || y.groups == 0 || held.clone().any(|h| h.covers(y)) {
            return;
        }
        let mut n = 0;
        for i in 0..self.len {
            let Some(&h) = self.of.get(i) else { break };
            if !y.covers(h)
                && let Some(d) = self.of.get_mut(n)
            {
                *d = h;
                n += 1;
            }
        }
        if let Some(d) = self.of.get_mut(n) {
            *d = y;
            self.len = n + 1;
        }
    }
}

pub(super) struct Table {
    /// Per state, one more than the most generic pips paid beside it (at most
    /// the cost's); 0 when no choice so far reaches the state.
    most: [u16; STATES],
    /// States in use; the last one is every typed and `{S}` pip paid.
    len: usize,
    /// Pips per demand group.
    need: [u16; GROUPS],
    /// Distance between states one pip of the group apart.
    stride: [usize; GROUPS],
    /// Every pip of the cost: no payment uses more sources or units.
    pips: u32,
    /// Table reads, the unit of work the tests bound.
    #[cfg(test)]
    pub(super) reads: u64,
}

impl Table {
    /// The table of `pips` with nothing paid; `None` past [`STATES`].
    pub(super) fn new(pips: &WidePips) -> Option<Self> {
        let (mut need, mut stride) = ([0u16; GROUPS], [0usize; GROUPS]);
        let (mut len, mut total) = (1usize, 0u32);
        for (g, (n, st)) in need.iter_mut().zip(&mut stride).enumerate() {
            *n = pips.count(pip_of(g));
            total += u32::from(*n);
            if g != G_GENERIC {
                *st = len;
                len *= usize::from(*n) + 1;
                if len > STATES {
                    return None;
                }
            }
        }
        // `most` holds one more than a generic count.
        if pips.generic == u16::MAX {
            return None;
        }
        let mut most = [0; STATES];
        most[0] = 1;
        Some(Self {
            most,
            len,
            need,
            stride,
            pips: total,
            #[cfg(test)]
            reads: 0,
        })
    }

    /// Whether the table is big enough for [`greedy`](Self::greedy) to be worth
    /// asking first: below this the table is cheaper than the question.
    pub(super) const fn wide(&self) -> bool {
        self.len > 32
    }

    /// One payment found by taking each source once, its units on the typed and
    /// `{S}` pips still open and the rest on generic: `true` is a real payment,
    /// `false` says nothing. Pool cells go first, then the buckets, then the
    /// flexible units.
    pub(super) fn greedy(&self, s: &Supply, admit: u128) -> bool {
        let (mut open, mut spare) = (self.need, 0u32);
        let mut take = |c: &Choices, n: u32| {
            for _ in 0..n {
                // The choice that covers most open pips, then the one that
                // keeps generic, then the larger one.
                let best = c.of.iter().take(c.len).max_by_key(|y| {
                    let room: u32 = (0..G_GENERIC)
                        .filter(|&g| (y.groups >> g) & 1 != 0)
                        .map(|g| u32::from(open.get(g).copied().unwrap_or(0)))
                        .sum();
                    (room.min(y.amt.into()), y.groups >> G_GENERIC, y.amt)
                });
                let Some(&y) = best else { return };
                let mut amt = y.amt;
                while amt > 0 {
                    let fullest = (0..G_GENERIC)
                        .filter(|&g| (y.groups >> g) & 1 != 0)
                        .max_by_key(|&g| open.get(g).copied().unwrap_or(0));
                    match fullest.and_then(|g| open.get_mut(g)) {
                        Some(n) if *n > 0 => *n -= 1,
                        _ => break,
                    }
                    amt -= 1;
                }
                if (y.groups >> G_GENERIC) & 1 != 0 {
                    spare += u32::from(amt);
                }
            }
        };
        for &c in &s.cells {
            let key = mana::key_of(c);
            if mana::count(c) > 0 && admits(admit, key) {
                take(&self.one(key, type_mask(key), mana::count(c)), 1);
            }
        }
        for b in 0..usize::from(s.multi.len).min(MULTI) {
            let n = u32::from(s.multi.count.get(b).copied().unwrap_or(0));
            take(&self.choices(s, b, admit), n.min(self.pips));
        }
        let flex = s.flex.keys.iter().zip(&s.flex.masks).zip(&s.flex.counts);
        for ((&key, &mask), &n) in flex.take(usize::from(s.flex.len).min(FLEX)) {
            let mask = mask & TYPE_BITS;
            if mask != 0 && admits(admit, key) {
                take(&self.one(key, mask, 1), u32::from(n).min(self.pips));
            }
        }
        let (typed, generic) = open.split_at(G_GENERIC);
        typed.iter().all(|&n| n == 0) && spare >= u32::from(generic.first().copied().unwrap_or(0))
    }

    /// Whether the sources of `s`, coupled ones left out, pay the cost under
    /// `admit`: fixed and flexible units first, then the buckets.
    pub(super) fn pays(&mut self, s: &Supply, admit: u128) -> bool {
        self.paid() || self.units(s, admit) || self.buckets(s, admit)
    }

    fn units(&mut self, s: &Supply, admit: u128) -> bool {
        for &c in &s.cells {
            let key = mana::key_of(c);
            if mana::count(c) > 0 && admits(admit, key) {
                let y = self.one(key, type_mask(key), mana::count(c));
                if self.add(&y, 1) {
                    return true;
                }
            }
        }
        let flex = s.flex.keys.iter().zip(&s.flex.masks).zip(&s.flex.counts);
        for ((&key, &mask), &n) in flex.take(usize::from(s.flex.len).min(FLEX)) {
            let mask = mask & TYPE_BITS;
            if mask != 0 && admits(admit, key) {
                let y = self.one(key, mask, 1);
                if self.add(&y, n) {
                    return true;
                }
            }
        }
        false
    }

    fn buckets(&mut self, s: &Supply, admit: u128) -> bool {
        (0..usize::from(s.multi.len).min(MULTI)).any(|b| {
            let c = self.choices(s, b, admit);
            self.add(&c, s.multi.count.get(b).copied().unwrap_or(0))
        })
    }

    /// The choices of one source of bucket `b`.
    fn choices(&self, s: &Supply, b: usize, admit: u128) -> Choices {
        let mut out = Choices::default();
        let m = &s.multi;
        let (Some(keys), Some(amts), Some(masks), Some(&n)) = (
            m.alt_key.get(b),
            m.alt_amt.get(b),
            m.alt_mask.get(b),
            m.n_alts.get(b),
        ) else {
            return out;
        };
        let alts = keys.iter().zip(amts).zip(masks);
        for ((&key, &amt), &mask) in alts.take(usize::from(n).min(ALTS)) {
            let amt = u16::from(amt);
            if mask == GEN_ONLY {
                out.push(Yield {
                    amt,
                    groups: self.named(G_GENERIC),
                });
            } else if !admits(admit, key) || (mask == 0 && mana::ty(key) == mana::NO_TYPE) {
                // CR 106.6, 106.5: mana that pays nothing here.
            } else if mask & ONE_TYPE == 0 {
                let mask = if mask == 0 { type_mask(key) } else { mask };
                out.push(self.yields(key, mask & TYPE_BITS, amt));
            } else {
                for t in (0..mana::TYPES).filter(|t| (mask >> t) & 1 != 0) {
                    out.push(self.yields(key, 1 << t, amt));
                }
            }
        }
        out
    }

    fn one(&self, key: u16, mask: u8, amt: u16) -> Choices {
        let mut out = Choices::default();
        out.push(self.yields(key, mask, amt));
        out
    }

    /// `amt` units of `key` that can be the types in `mask`.
    fn yields(&self, key: u16, mask: u8, amt: u16) -> Yield {
        let groups = (0..GROUPS)
            .filter(|&g| accepts(g, key, mask))
            .fold(0, |s, g| s | self.named(g));
        Yield { amt, groups }
    }

    /// Group `g`'s bit when the cost has a pip of it.
    fn named(&self, g: usize) -> u8 {
        u8::from(self.need.get(g).is_some_and(|&n| n > 0)) << g
    }

    /// Whether every pip is paid.
    fn paid(&self) -> bool {
        let generic = self.need.get(G_GENERIC).copied().unwrap_or(0);
        self.most.get(self.len - 1).is_some_and(|&m| m > generic)
    }

    /// Adds `n` sources that each take one of `c`, or none of them; whether
    /// the cost is paid then.
    fn add(&mut self, c: &Choices, n: u8) -> bool {
        if c.len == 0 {
            return false;
        }
        for _ in 0..u32::from(n).min(self.pips) {
            // A source only adds pips, so a state reads lower states alone:
            // downwards, each still without this source.
            for s in (0..self.len).rev() {
                let mut best = self.most.get(s).copied().unwrap_or(0);
                for &y in c.of.iter().take(c.len) {
                    best = best.max(self.before(s, 0, y));
                }
                if let Some(m) = self.most.get_mut(s) {
                    *m = best;
                }
            }
            if self.paid() {
                return true;
            }
        }
        false
    }

    /// The best entry for state `s` with `y`'s units spread over its groups
    /// from `g` on, what is left of them going to generic.
    fn before(&mut self, s: usize, g: usize, y: Yield) -> u16 {
        let typed = (g..G_GENERIC).find(|&g| (y.groups >> g) & 1 != 0);
        let Some(g) = typed.filter(|_| y.amt > 0) else {
            #[cfg(test)]
            {
                self.reads += 1;
            }
            let m = self.most.get(s).copied().unwrap_or(0);
            let generic = self.need.get(G_GENERIC).copied().unwrap_or(0);
            return if m == 0 || (y.groups >> G_GENERIC) & 1 == 0 {
                m
            } else {
                m.saturating_add(y.amt).min(generic + 1)
            };
        };
        let (st, n) = (
            self.stride.get(g).copied().unwrap_or(1),
            self.need.get(g).copied().unwrap_or(0),
        );
        let paid = (s / st % (usize::from(n) + 1)) as u16;
        let mut best = 0;
        for x in 0..=paid.min(y.amt) {
            let rest = Yield {
                amt: y.amt - x,
                ..y
            };
            best = best.max(self.before(s - usize::from(x) * st, g + 1, rest));
        }
        best
    }
}

#[cfg(test)]
mod tests;
