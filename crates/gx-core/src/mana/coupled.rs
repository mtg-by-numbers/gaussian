//! `gx-core::mana::coupled`: mana abilities whose own cost includes mana
//! (CR 605.1a, 601.2g, 605.3a, 601.2h), as a seat's supply holds them.
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! A mana ability is one that could add mana whatever its cost (CR 605.1a),
//! and the caster may activate one while paying (601.2g, 605.3a), paying its
//! mana cost from mana the other sources make. Such a source is not a unit
//! of the supply but a conversion: some of the other units go into its cost
//! and its yield comes out. [`Coupled`] holds those sources (a `{T}` ability
//! with one constant `ADD_MANA` word and no cost part past mana and `{T}`),
//! and [`pays`] decides a cost the plain supply cannot pay by trying each
//! number of activations of each, and each way to pay their costs from the
//! supply's cells and flexible units, then the exact matching on what is
//! left plus the yields. Exact within its limits, which only ever refuse:
//! a yield pays the cost being paid and never another such ability's cost,
//! a restricted unit or a multi-unit alternative pays no such cost, and a
//! search past [`BUDGET`] steps answers false. Fixed arrays, no allocation
//! (D2).

use gx_prog::spell::Pips;
use gx_state::event::mana;

use super::{FLEX, GROUPS, Supply, TYPE_BITS, accepts, pays_base, pip_of, type_mask};

/// Distinct coupled sources a supply holds (identical ones are counted).
pub const COUPLED: usize = 4;

/// Search steps [`pays`] takes before it answers false.
const BUDGET: u32 = 512;

/// The coupled sources of a supply: per entry its mana cost, the one word it
/// adds, and how many identical sources there are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Coupled {
    /// Entries held.
    pub len: u8,
    /// Each entry's mana cost.
    pub cost: [Pips; COUPLED],
    /// Each entry's yield, one mana word.
    pub word: [u32; COUPLED],
    /// Identical sources in each entry.
    pub count: [u8; COUPLED],
}

impl Coupled {
    /// Zeroed literal for [`Supply::of`]: zeroed in place.
    #[inline(always)]
    pub(crate) const fn zeroed() -> Self {
        Self {
            len: 0,
            cost: [[0; 8]; COUPLED],
            word: [0; COUPLED],
            count: [0; COUPLED],
        }
    }

    /// Adds one source that pays `cost` to add `word`: merged into an equal
    /// entry, else a new one; `false`, nothing added, when there is no room.
    pub fn push(&mut self, cost: Pips, word: u32) -> bool {
        let n = usize::from(self.len).min(COUPLED);
        for i in 0..n {
            if self.cost.get(i) == Some(&cost) && self.word.get(i) == Some(&word) {
                return match self.count.get_mut(i) {
                    Some(c) if *c < u8::MAX => {
                        *c += 1;
                        true
                    }
                    _ => false,
                };
            }
        }
        match (
            self.cost.get_mut(n),
            self.word.get_mut(n),
            self.count.get_mut(n),
        ) {
            (Some(c), Some(w), Some(k)) => {
                (*c, *w, *k) = (cost, word, 1);
                self.len += 1;
                true
            }
            _ => false,
        }
    }

    /// The most units the entries add net of their costs: an upper bound
    /// for [`Supply::units`].
    pub(crate) fn units_upper(&self) -> u32 {
        let n = usize::from(self.len).min(COUPLED);
        let mut out = 0u32;
        for ((c, &w), &k) in self.cost.iter().zip(&self.word).zip(&self.count).take(n) {
            let paid: u32 = c.iter().map(|&p| u32::from(p)).sum();
            let added = (w >> 16) & 0xff;
            out = out.saturating_add(added.saturating_sub(paid).saturating_mul(u32::from(k)));
        }
        out
    }
}

/// Whether `s` pays `pips` with some of its coupled sources activated (CR
/// 601.2g, 605.3a, 601.2h): their costs paid from its cells and flexible
/// units, their yields added to what is left.
pub(crate) fn pays(s: &Supply, pips: &Pips, admit: u128) -> bool {
    let mut base = *s;
    base.coupled.len = 0;
    let mut search = Search {
        c: &s.coupled,
        pips,
        admit,
        budget: BUDGET,
    };
    let first = s.coupled.count.first().copied().unwrap_or(0);
    search.entry(0, first, &base, &[0; mana::CELLS], false)
}

/// One search over the coupled entries of a supply.
struct Search<'a> {
    c: &'a Coupled,
    pips: &'a Pips,
    admit: u128,
    budget: u32,
}

impl Search<'_> {
    /// Entry `i` with `left` sources not yet activated, over supply `sup`
    /// and the yields so far: activate one more, or move to the next entry;
    /// past the last, the yields join `sup` and the matching decides.
    fn entry(
        &mut self,
        i: usize,
        left: u8,
        sup: &Supply,
        yields: &[u32; mana::CELLS],
        any: bool,
    ) -> bool {
        if self.budget == 0 {
            return false;
        }
        self.budget -= 1;
        if i >= usize::from(self.c.len).min(COUPLED) {
            if !any {
                return false;
            }
            let mut t = *sup;
            for &w in yields {
                if mana::count(w) > 0 {
                    super::merge(&mut t.cells, w);
                }
            }
            return pays_base(&t, self.pips, self.admit);
        }
        if left > 0
            && let (Some(&cost), Some(&w)) = (self.c.cost.get(i), self.c.word.get(i))
        {
            let mut y = *yields;
            super::merge(&mut y, w);
            if self.cost(i, left - 1, sup, cost, 0, &y) {
                return true;
            }
        }
        let next = self.c.count.get(i + 1).copied().unwrap_or(0);
        self.entry(i + 1, next, sup, yields, any)
    }

    /// Pays the rest `rem` of one activation's cost from `sup`, a unit at a
    /// time, the first owed group first; within a group the units are taken
    /// in node order from `from`, so each multiset of nodes is tried once.
    /// Only unrestricted units pay it (CR 106.6).
    fn cost(
        &mut self,
        i: usize,
        left: u8,
        sup: &Supply,
        rem: Pips,
        from: usize,
        yields: &[u32; mana::CELLS],
    ) -> bool {
        let Some(g) = (0..GROUPS).find(|&g| rem.get(pip_of(g)).is_some_and(|&p| p > 0)) else {
            return self.entry(i, left, sup, yields, true);
        };
        let mut rest = rem;
        if let Some(p) = rest.get_mut(pip_of(g)) {
            *p -= 1;
        }
        let same = rest.get(pip_of(g)).is_some_and(|&p| p > 0);
        let flex = usize::from(sup.flex.len).min(FLEX);
        for node in from..mana::CELLS + flex {
            if self.budget == 0 {
                return false;
            }
            let Some(next) = take(sup, node, g) else {
                continue;
            };
            if self.cost(i, left, &next, rest, if same { node } else { 0 }, yields) {
                return true;
            }
        }
        false
    }
}

/// `sup` less one unrestricted unit of node `node` (a cell, then a flexible
/// bucket) that pays a pip of group `g`, or None when it has none.
fn take(sup: &Supply, node: usize, g: usize) -> Option<Supply> {
    let mut out = *sup;
    if node < mana::CELLS {
        let c = out.cells.get_mut(node)?;
        let (key, n) = (mana::key_of(*c), mana::count(*c));
        if n == 0 || mana::class(key) != 0 || !accepts(g, key, type_mask(key)) {
            return None;
        }
        *c = u32::from(key) | u32::from(n - 1) << 16;
        return Some(out);
    }
    let b = node - mana::CELLS;
    let key = *out.flex.keys.get(b)?;
    let mask = out.flex.masks.get(b)? & TYPE_BITS;
    let n = out.flex.counts.get_mut(b)?;
    if *n == 0 || mask == 0 || mana::class(key) != 0 || !accepts(g, key, mask) {
        return None;
    }
    *n -= 1;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const U: u8 = 1;
    const C: u8 = 5;

    const fn key(ty: u8) -> u16 {
        mana::key(0, ty, mana::GENERIC)
    }

    /// `n` units of type `ty` in the first cells, and a coupled source that
    /// pays `{U}` to add `{C}{C}{C}`.
    fn board(units: &[(u8, u8)]) -> Supply {
        let mut s = Supply::of([0; mana::CELLS]);
        for &(ty, n) in units {
            super::super::merge(&mut s.cells, mana::word(key(ty), n));
        }
        let mut cost: Pips = [0; 8];
        cost[usize::from(U)] = 1;
        assert!(s.coupled.push(cost, mana::word(key(C), 3)));
        s
    }

    fn pips(u: u8, generic: u8) -> Pips {
        let mut p: Pips = [0; 8];
        p[usize::from(U)] = u;
        p[gx_prog::spell::GENERIC] = generic;
        p
    }

    /// CR 601.2g, 605.3a: one `{U}` into the source, `{C}{C}{C}` and two
    /// `{U}` out; the unit it spends pays nothing else.
    #[test]
    fn a_coupled_source_converts_and_spends_its_cost() {
        let s = board(&[(U, 3)]);
        assert!(super::super::pays(&s, &pips(1, 3), 0), "{{3}}{{U}}");
        assert!(
            !super::super::pays(&s, &pips(1, 5), 0),
            "{{5}}{{U}}: five at most"
        );
        assert!(
            !super::super::pays(&s, &pips(3, 1), 0),
            "{{1}}{{U}}{{U}}{{U}}"
        );
        assert_eq!(s.units(), 5);
    }

    /// A yield never pays its own cost: with no other mana nothing is added.
    #[test]
    fn a_yield_pays_not_its_own_cost() {
        let s = board(&[]);
        assert!(!super::super::pays(&s, &pips(0, 1), 0));
        let s = board(&[(C, 1)]);
        assert!(
            !super::super::pays(&s, &pips(0, 2), 0),
            "{{C}} pays no {{U}}"
        );
    }
}
