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
//! with up to [`COUPLED_WORDS`] constant `ADD_MANA` words and no cost part
//! past mana and `{T}`),
//! with the one word its source adds through a cost-free `{T}` mana ability
//! instead (CR 605.3a: one `{T}` pays one of them), and [`pays`] decides a cost the plain supply cannot pay by trying each
//! number of activations of each, and each way to pay their costs from the
//! supply's cells and flexible units, then the exact matching on what is
//! left plus the yields; an activation first takes that cost-free word out
//! of the supply, so a source never adds both nor pays its own cost. Exact within its limits, which only ever refuse:
//! a yield pays the cost being paid and never another such ability's cost,
//! a restricted unit or a multi-unit alternative pays no such cost, and a
//! search past [`BUDGET`] steps answers false. Fixed arrays, no allocation
//! (D2).

use gx_prog::spell::Pips;
use gx_state::event::mana;

use super::{FLEX, GROUPS, Supply, TYPE_BITS, accepts, pays_base, pip_of, type_mask};

/// Distinct coupled sources a supply holds (identical ones are counted).
pub const COUPLED: usize = 4;

/// Distinct constant `ADD_MANA` words one coupled entry holds (two covers
/// two-colour filter lands `{1}, {T}: Add {A}{B}`).
pub const COUPLED_WORDS: usize = 2;

/// Search steps [`pays`] takes before it answers false.
const BUDGET: u32 = 512;

/// The coupled sources of a supply: per entry its mana cost, the words it
/// adds (sorted, zeros last), the word its source's cost-free `{T}` ability
/// adds into the cells instead (0: none), and how many identical sources
/// there are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Coupled {
    /// Entries held.
    pub len: u8,
    /// Each entry's mana cost.
    pub cost: [Pips; COUPLED],
    /// Each entry's yield, up to [`COUPLED_WORDS`] mana words.
    pub words: [[u32; COUPLED_WORDS]; COUPLED],
    /// Each entry's forfeited word: what its source's cost-free `{T}` mana
    /// ability merged into the cells, taken out when the entry is activated
    /// (CR 605.3a); 0 for a source with no such ability.
    pub free: [u32; COUPLED],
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
            words: [[0; COUPLED_WORDS]; COUPLED],
            free: [0; COUPLED],
            count: [0; COUPLED],
        }
    }

    /// Adds one source that pays `cost` to add one `word`.
    pub fn push(&mut self, cost: Pips, word: u32) -> bool {
        self.push_words(cost, [word, 0])
    }

    /// Adds one source that pays `cost` to add `words` (up to [`COUPLED_WORDS`]);
    /// merges into an equal entry, else appends; `false` when full.
    pub fn push_words(&mut self, cost: Pips, words: [u32; COUPLED_WORDS]) -> bool {
        self.push_with_free(cost, words, 0)
    }

    /// [`push_words`](Self::push_words) for a source whose cost-free `{T}`
    /// mana ability merged `free` into the cells (0: none); entries merge
    /// only when `free` is equal too.
    pub fn push_with_free(
        &mut self,
        cost: Pips,
        mut words: [u32; COUPLED_WORDS],
        free: u32,
    ) -> bool {
        let [a, b] = words;
        if a == 0 {
            words = [b, 0];
        } else if b != 0 {
            let (k0, k1) = (mana::key_of(a), mana::key_of(b));
            if k0 == k1
                && let Some(sum) = (((a >> 16) & 0xff) as u8).checked_add(((b >> 16) & 0xff) as u8)
            {
                words = [mana::word(k0, sum), 0];
            } else if a > b {
                words = [b, a];
            }
        }
        let n = usize::from(self.len).min(COUPLED);
        for i in 0..n {
            if self.cost.get(i) == Some(&cost)
                && self.words.get(i) == Some(&words)
                && self.free.get(i) == Some(&free)
            {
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
            self.words.get_mut(n),
            self.free.get_mut(n),
            self.count.get_mut(n),
        ) {
            (Some(c), Some(w), Some(f), Some(k)) => {
                (*c, *w, *f, *k) = (cost, words, free, 1);
                self.len += 1;
                true
            }
            _ => false,
        }
    }

    /// The most units the entries add net of their costs and forfeited
    /// words: an upper bound for [`Supply::units`].
    pub(crate) fn units_upper(&self) -> u32 {
        let n = usize::from(self.len).min(COUPLED);
        let mut out = 0u32;
        let entries = self.cost.iter().zip(&self.words).zip(&self.free);
        for (((c, ws), &f), &k) in entries.zip(&self.count).take(n) {
            let paid: u32 =
                c.iter().map(|&p| u32::from(p)).sum::<u32>() + u32::from(mana::count(f));
            let added: u32 = ws.iter().map(|&w| (w >> 16) & 0xff).sum();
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
            && let (Some(&cost), Some(&ws), Some(&f)) =
                (self.c.cost.get(i), self.c.words.get(i), self.c.free.get(i))
            && let Some(rest) = forfeit(sup, f)
        {
            let mut y = *yields;
            for w in ws {
                if mana::count(w) > 0 {
                    super::merge(&mut y, w);
                }
            }
            if self.cost(i, left - 1, &rest, cost, 0, &y) {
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

/// `sup` less the word `w` a coupled source's cost-free `{T}` ability merged
/// into its cells (CR 605.3a: activating the coupled ability taps the source
/// instead), or None when the cells no longer hold it. Units of one key are
/// fungible, so which source's unit leaves does not matter.
fn forfeit(sup: &Supply, w: u32) -> Option<Supply> {
    let n = mana::count(w);
    if n == 0 {
        return Some(*sup);
    }
    let key = mana::key_of(w);
    let mut out = *sup;
    let c = out
        .cells
        .iter_mut()
        .find(|c| mana::count(**c) >= n && mana::key_of(**c) == key)?;
    *c = u32::from(key) | u32::from(mana::count(*c) - n) << 16;
    Some(out)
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

    /// CR 601.2g, 605.1a: `{1}, {T}: Add {U}{B}` beside two `{G}` pays `{U}`,
    /// `{2}{U}`, and `{1}{U}{B}`, not `{3}{U}`; beside one `{G}` it never pays `{G}{U}`.
    #[test]
    fn a_two_word_filter_land_pays_exact_costs() {
        let mut one: Pips = [0; 8];
        one[gx_prog::spell::GENERIC] = 1;
        let ub = [mana::word(key(U), 1), mana::word(key(2), 1)];
        let mk = |g: u8| {
            let mut s = Supply::of([0; mana::CELLS]);
            super::super::merge(&mut s.cells, mana::word(key(4), g));
            assert!(s.coupled.push_words(one, ub));
            s
        };
        let two_g = mk(2);
        assert_eq!(two_g.units(), 3);
        assert!(super::super::pays(&two_g, &pips(1, 0), 0));
        assert!(super::super::pays(&two_g, &pips(1, 2), 0));
        assert!(!super::super::pays(&two_g, &pips(1, 3), 0));
        assert!(super::super::pays(&two_g, &[0, 1, 1, 0, 0, 0, 0, 1], 0));
        assert!(!super::super::pays(&mk(1), &[0, 1, 0, 0, 1, 0, 0, 0], 0));
    }

    /// CR 601.2g, 605.3a (#3820): two `{G}` and one `{W}` sources, and two
    /// sources each with `{T}: Add {G}` or `{2}{G}{G}, {T}: Add` six `{G}`
    /// only creature spells spend. One of the two converts, its own `{G}`
    /// forfeited and the other four paying its cost: `{4}{G}{G}` for a
    /// creature, never for anything else, never `{5}{G}{G}`, and both never.
    #[test]
    fn a_source_that_converts_forfeits_its_own_free_unit() {
        const G: u8 = 4;
        let gx = mana::word(key(G), 1);
        let mut cost: Pips = [0; 8];
        (cost[usize::from(G)], cost[gx_prog::spell::GENERIC]) = (2, 2);
        let six = mana::word(mana::key(1, G, mana::GENERIC), 6);
        let mut s = Supply::of([0; mana::CELLS]);
        super::super::merge(&mut s.cells, mana::word(key(G), 4));
        super::super::merge(&mut s.cells, mana::word(key(0), 1));
        assert!(s.coupled.push_with_free(cost, [six, 0], gx));
        assert!(s.coupled.push_with_free(cost, [six, 0], gx));
        assert_eq!((s.coupled.len, s.coupled.count[0]), (1, 2));
        assert_eq!(s.units(), 7, "an upper bound: 5 + 2 x (6 - 4 - 1)");
        let mut want: Pips = [0; 8];
        (want[usize::from(G)], want[gx_prog::spell::GENERIC]) = (2, 4);
        assert!(super::super::pays(&s, &want, 1 << 1), "creature");
        assert!(!super::super::pays(&s, &want, 0), "not a creature");
        want[gx_prog::spell::GENERIC] = 5;
        assert!(!super::super::pays(&s, &want, 1 << 1), "seven from five");
        // Without the forfeit, the converting source's own {G} would make
        // {5}{G}{G} look payable; with one ramp source and three others, the
        // cost takes all four and nothing else is left.
        let mut one = Supply::of([0; mana::CELLS]);
        super::super::merge(&mut one.cells, mana::word(key(G), 3));
        super::super::merge(&mut one.cells, mana::word(key(0), 1));
        assert!(one.coupled.push_with_free(cost, [six, 0], gx));
        want[gx_prog::spell::GENERIC] = 4;
        assert!(
            !super::super::pays(&one, &want, 1 << 1),
            "its own {{G}} pays no cost"
        );
        assert!(super::super::pays(&one, &pips(0, 4), 0), "four as they are");
    }
}
