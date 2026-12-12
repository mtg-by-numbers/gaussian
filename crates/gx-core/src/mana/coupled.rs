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
//! a restricted unit or a multi-unit alternative pays no such cost (a source
//! of several alternatives pays it with its one unrestricted unit), and a
//! search past [`BUDGET`] steps answers false. Fixed arrays, no allocation
//! (D2).

use gx_prog::spell::{GENERIC, Pips};
use gx_state::event::mana;

use super::multi;
use super::{FLEX, GROUPS, Supply, TYPE_BITS, accepts, pays_base, pip_of, type_mask};
use crate::cost::{PipCost, WidePips};

/// Distinct coupled sources a supply holds (identical ones are counted).
pub const COUPLED: usize = 4;

/// Distinct constant `ADD_MANA` words one coupled entry holds (two covers
/// two-colour filter lands `{1}, {T}: Add {A}{B}`).
pub const COUPLED_WORDS: usize = 2;

/// [`Coupled::count`] sentinel for an unlimited repeatable mana filter.
pub const REPEAT: u8 = u8::MAX;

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
    /// Each entry's yield, up to [`COUPLED_WORDS`] mana words; a split
    /// colour-choice entry packs its type mask in `words[i][0]` bits `24..30`
    /// with `ty = NO_TYPE` and `words[i][1] = 0`.
    pub words: [[u32; COUPLED_WORDS]; COUPLED],
    /// Each entry's forfeited word: what its source's cost-free `{T}` mana
    /// ability merged into the cells, taken out when the entry is activated
    /// (CR 605.3a); 0 for a source with no such ability.
    pub free: [u32; COUPLED],
    /// Identical sources in each entry.
    pub count: [u8; COUPLED],
}

/// Encodes a colour-choice word of `n` units of one chosen type for
/// [`Coupled::push_entry`] (CR 106.1: the units share the choice).
pub(crate) fn flex_word(key: u16, mask: u8, n: u8) -> u32 {
    mana::word((key & 0xf0ff) | (u16::from(mana::NO_TYPE) << 8), n)
        | (u32::from(mask & TYPE_BITS) << 24)
}

/// A colour-choice word's bit: its units are each chosen on their own (CR
/// 106.1: the bundles of one ability per way to make them), not one type for
/// all of them.
pub(crate) const INDEPENDENT: u32 = 1 << 30;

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
    pub fn push_with_free(&mut self, cost: Pips, words: [u32; COUPLED_WORDS], free: u32) -> bool {
        self.push_entry(cost, words, free, 1)
    }

    /// Adds a coupled entry with forfeited `free` word and activation budget
    /// `count` (`1..255` or [`REPEAT`]).
    pub fn push_entry(
        &mut self,
        cost: Pips,
        mut words: [u32; COUPLED_WORDS],
        free: u32,
        count: u8,
    ) -> bool {
        if count == 0 {
            return true;
        }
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
                    Some(c) if *c == REPEAT || count == REPEAT => {
                        *c = REPEAT;
                        true
                    }
                    Some(c) if c.checked_add(count).is_some_and(|s| s < REPEAT) => {
                        *c += count;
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
                (*c, *w, *f, *k) = (cost, words, free, count);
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

#[derive(Clone, Copy)]
struct Yields([u32; mana::CELLS], [(u16, u8, u8); COUPLED], u8);

impl Yields {
    const EMPTY: Self = Self([0; mana::CELLS], [(0, 0, 0); COUPLED], 0);
    fn empty(&self) -> bool {
        self.2 == 0 && self.0.iter().all(|&c| mana::count(c) == 0)
    }
    fn push_f(&mut self, k: u16, m: u8, add: u8) {
        let n = usize::from(self.2).min(COUPLED);
        if let Some(e) = self.1.iter_mut().take(n).find(|e| e.0 == k && e.1 == m) {
            e.2 = e.2.saturating_add(add);
        } else if let Some(slot) = self.1.get_mut(n) {
            (*slot, self.2) = ((k, m, add), self.2 + 1);
        }
    }
    fn add(&mut self, ws: [u32; COUPLED_WORDS]) {
        let m = (ws[0] >> 24) as u8 & TYPE_BITS;
        if m != 0 {
            let n = if ws[0] & INDEPENDENT != 0 {
                ((ws[0] >> 16) & 0xff) as u8
            } else {
                1
            };
            self.push_f(mana::key_of(ws[0]), m, n);
        } else {
            ws.into_iter().for_each(|w| super::merge(&mut self.0, w));
        }
    }
    fn merge(&mut self, o: &Self) {
        o.0.iter().for_each(|&w| super::merge(&mut self.0, w));
        o.1.iter()
            .take(usize::from(o.2))
            .for_each(|&(k, m, c)| self.push_f(k, m, c));
    }
    fn apply(&self, t: &mut Supply) -> bool {
        self.0.iter().for_each(|&w| super::merge(&mut t.cells, w));
        self.1
            .iter()
            .take(usize::from(self.2))
            .all(|&(k, m, c)| (0..c).all(|_| t.flex.push_counted(k, m)))
    }
}

/// Whether `s` pays `pips` with some of its coupled sources activated (CR
/// 601.2g, 605.3a, 601.2h): their costs paid from its cells and flexible
/// units, their yields added to what is left.
pub(crate) fn pays(s: &Supply, pips: &WidePips, admit: u128) -> bool {
    let (base, mut search) = Search::new(s, pips, admit);
    let st = (&base, &Yields::EMPTY, &Yields::EMPTY, s.coupled.count);
    search.entry((0, 1), 0, st, false)
}

/// Whether `s` pays `cost` then (with `added`) pays `pips` (CR 601.2g).
pub(crate) fn pays_after(
    s: &Supply,
    (cost, added): (&Pips, &[u32; mana::CELLS]),
    pips: &impl PipCost,
    admit: u128,
) -> bool {
    let pips = pips.wide();
    let (base, mut search) = Search::new(s, &pips, admit);
    let cur = Yields(*added, [(0, 0, 0); COUPLED], 0);
    let st = (&base, &Yields::EMPTY, &cur, s.coupled.count);
    search.cost((usize::MAX, 0), st, *cost, 0, None)
}

/// One search over the coupled entries of a supply.
struct Search<'a> {
    c: &'a Coupled,
    pips: &'a WidePips,
    admit: u128,
    budget: u32,
}

impl<'a> Search<'a> {
    fn new(s: &'a Supply, pips: &'a WidePips, admit: u128) -> (Supply, Self) {
        let mut base = *s;
        base.coupled.len = 0;
        let search = Self {
            c: &s.coupled,
            pips,
            admit,
            budget: BUDGET,
        };
        (base, search)
    }

    /// The types worth choosing for `m`'s `n`-unit word: each one a pip of
    /// the cost or of an entry's cost asks for, and one other when generic
    /// is owed anywhere (units of an unasked type pay only generic alike).
    fn choices(&self, m: u8) -> u8 {
        let (mut want, mut generic) = (0u8, self.pips.generic > 0);
        for (t, &p) in self.pips.typed.iter().take(mana::TYPES).enumerate() {
            want |= u8::from(p > 0) << t;
        }
        for c in self
            .c
            .cost
            .iter()
            .take(usize::from(self.c.len).min(COUPLED))
        {
            generic |= c.get(GENERIC).is_some_and(|&p| p > 0);
            for (t, &p) in c.iter().take(mana::TYPES).enumerate() {
                want |= u8::from(p > 0) << t;
            }
        }
        let other = m & !want;
        let one = other.isolate_lowest_one();
        (m & want) | if generic { one } else { 0 }
    }

    /// The words an entry's yield `ws` can add: itself, or for a colour
    /// choice of `n > 1` units one plain word per type worth choosing (one
    /// type for all `n`, CR 106.1).
    fn alts(&self, ws: [u32; COUPLED_WORDS]) -> ([[u32; COUPLED_WORDS]; mana::TYPES], usize) {
        let mut out = [[0; COUPLED_WORDS]; mana::TYPES];
        let (m, n) = (
            (ws[0] >> 24) as u8 & TYPE_BITS,
            ((ws[0] >> 16) & 0xff) as u8,
        );
        if m == 0 || n < 2 || ws[0] & INDEPENDENT != 0 {
            return ([ws; mana::TYPES], 1);
        }
        let key = mana::key_of(ws[0]) & 0xf0ff;
        let tries = self.choices(m);
        let mut len = 0;
        for t in (0..mana::TYPES as u8).filter(|&t| tries >> t & 1 == 1) {
            if let Some(o) = out.get_mut(len) {
                *o = [mana::word(key | (u16::from(t) << 8), n), 0];
                len += 1;
            }
        }
        (out, len)
    }

    fn entry(
        &mut self,
        (i, passes): (usize, u8),
        min_first: usize,
        (sup, avail, cur, left): (&Supply, &Yields, &Yields, [u8; COUPLED]),
        any: bool,
    ) -> bool {
        if self.budget == 0 {
            return false;
        }
        self.budget -= 1;
        let n = usize::from(self.c.len).min(COUPLED);
        if i >= n {
            let mut t = *sup;
            if !any {
                return false;
            }
            if avail.apply(&mut t) && pays_base(&t, self.pips, self.admit) {
                return true;
            }
            let chain = n >= 2 || left.iter().take(n).any(|&l| l > 0 && l < REPEAT);
            let st = (sup, avail, &Yields::EMPTY, left);
            return passes > 0
                && !avail.empty()
                && chain
                && self.entry((0, passes - 1), 0, st, false);
        }
        let mut next = *avail;
        next.merge(cur);
        if self.entry((i + 1, passes), 0, (sup, &next, &Yields::EMPTY, left), any) {
            return true;
        }
        if left.get(i).copied().unwrap_or(0) > 0
            && let (Some(&cost), Some(&ws), Some(&f)) =
                (self.c.cost.get(i), self.c.words.get(i), self.c.free.get(i))
            && let Some(rest) = forfeit(sup, f)
        {
            let mut nl = left;
            if let Some(l) = nl.get_mut(i) {
                *l -= u8::from(*l != REPEAT);
            }
            let (alts, len) = self.alts(ws);
            return alts.iter().take(len).any(|&w| {
                let mut nc = *cur;
                nc.add(w);
                self.cost((i, passes), (&rest, avail, &nc, nl), cost, min_first, None)
            });
        }
        false
    }

    fn cost(
        &mut self,
        step: (usize, u8),
        (sup, avail, cur, left): (&Supply, &Yields, &Yields, [u8; COUPLED]),
        rem: Pips,
        from: usize,
        first: Option<usize>,
    ) -> bool {
        let Some(g) = (0..GROUPS).find(|&g| rem.get(pip_of(g)).is_some_and(|&p| p > 0)) else {
            if step.0 != usize::MAX {
                return self.entry(step, first.unwrap_or(0), (sup, avail, cur, left), true);
            }
            let mut t = *sup;
            cur.apply(&mut t);
            let st = (&t, &Yields::EMPTY, &Yields::EMPTY, left);
            return self.budget > 0 && {
                self.budget -= 1;
                pays_base(&t, self.pips, self.admit)
                    || (self.c.len > 0 && self.entry((0, 1), 0, st, false))
            };
        };
        let mut rest = rem;
        if let Some(p) = rest.get_mut(pip_of(g)) {
            *p -= 1;
        }
        let same = rest.get(pip_of(g)).is_some_and(|&p| p > 0);
        let sn = mana::CELLS + usize::from(sup.flex.len).min(FLEX) + multi_nodes(sup);
        let ex = usize::from(!avail.empty()) * (mana::CELLS + usize::from(avail.2).min(COUPLED));
        for node in from..sn + ex {
            if self.budget == 0 {
                return false;
            }
            let next_from = if same { node } else { 0 };
            let next_first = first.or(Some(node));
            if let Some((ns, na)) = take_any(sup, avail, sn, node, g)
                && self.cost(step, (&ns, &na, cur, left), rest, next_from, next_first)
            {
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

fn take_any(
    sup: &Supply,
    avail: &Yields,
    sn: usize,
    node: usize,
    g: usize,
) -> Option<(Supply, Yields)> {
    if node < sn {
        return take(sup, node, g).map(|s| (s, *avail));
    }
    let (mut a, rel) = (*avail, node - sn);
    if let Some(c) = a.0.get_mut(rel) {
        let (key, n) = (mana::key_of(*c), mana::count(*c));
        if n == 0 || mana::class(key) != 0 || !accepts(g, key, type_mask(key)) {
            return None;
        }
        *c = u32::from(key) | u32::from(n - 1) << 16;
        return Some((*sup, a));
    }
    let e = a.1.get_mut(rel - mana::CELLS)?;
    let mask = e.1 & TYPE_BITS;
    if e.2 == 0 || mask == 0 || mana::class(e.0) != 0 || !accepts(g, e.0, mask) {
        return None;
    }
    e.2 -= 1;
    Some((*sup, a))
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
    let fl = usize::from(out.flex.len).min(FLEX);
    if b >= fl {
        return take_multi(&mut out, b - fl, g).then_some(out);
    }
    let key = *out.flex.keys.get(b)?;
    let mask = out.flex.masks.get(b)? & TYPE_BITS;
    let n = out.flex.counts.get_mut(b)?;
    if *n == 0 || mask == 0 || mana::class(key) != 0 || !accepts(g, key, mask) {
        return None;
    }
    *n -= 1;
    Some(out)
}

/// Multi-source buckets a cost's search may take a unit from.
fn multi_nodes(sup: &Supply) -> usize {
    if gx_state::mutant::on("coupled-cost-skips-multi") {
        return 0;
    }
    usize::from(sup.multi.len).min(multi::MULTI)
}

/// Takes the source of bucket `b` of `out.multi` out of it when one of its
/// alternatives is one unrestricted unit that pays a pip of group `g` (CR
/// 605.3a: the source's one `{T}` makes that unit or another alternative, and
/// the cost is paid with that unit; CR 106.6: a restricted alternative is
/// not one that pays, so a land with a restricted second ability still pays
/// with its plain one).
fn take_multi(out: &mut Supply, b: usize, g: usize) -> bool {
    let n = usize::from(out.multi.n_alts.get(b).copied().unwrap_or(0)).min(multi::ALTS);
    let (Some(&keys), Some(&amts), Some(&masks)) = (
        out.multi.alt_key.get(b),
        out.multi.alt_amt.get(b),
        out.multi.alt_mask.get(b),
    ) else {
        return false;
    };
    let pays = keys
        .iter()
        .zip(&amts)
        .zip(&masks)
        .take(n)
        .any(|((&k, &a), &m)| {
            let types = if m & TYPE_BITS != 0 {
                m & TYPE_BITS
            } else {
                type_mask(k)
            };
            a == 1
                && mana::class(k) == 0
                && m & !(TYPE_BITS | multi::GEN_ONLY) == 0
                && if m & multi::GEN_ONLY != 0 {
                    g == super::G_GENERIC
                } else {
                    accepts(g, k, types)
                }
        });
    pays && match (keys.get(..n), amts.get(..n), masks.get(..n)) {
        (Some(k), Some(a), Some(m)) => out.multi.remove_one(k, a, m),
        _ => false,
    }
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

    /// CR 106.6, 605.3a: a source of two alternatives, `{C}` or one restricted
    /// unit, pays the `{1}` of a source that converts it.
    #[test]
    fn a_multi_source_pays_a_filters_cost_with_its_plain_unit() {
        let mut s = Supply::of([0; mana::CELLS]);
        let restricted = mana::key(1, U, mana::GENERIC);
        assert!(s.multi.push(&[key(C), restricted], &[1, 1]));
        let mut cost: Pips = [0; 8];
        cost[GENERIC] = 1;
        assert!(s.coupled.push(cost, mana::word(key(U), 2)));
        assert!(super::super::pays(&s, &pips(2, 0), 0));
        assert!(!super::super::pays(&s, &pips(3, 0), 0));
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
        let (one, mut b, mut ww) = (pips(0, 1), Supply::of([0; mana::CELLS]), [0; mana::CELLS]);
        super::super::merge(&mut b.cells, mana::word(key(2), 1));
        ww[0] = mana::word(key(0), 2);
        assert!(!pays_after(&b, (&one, &ww), &[1, 0, 1, 0, 0, 0, 0, 0], 0));
        assert!(pays_after(&b, (&one, &ww), &[2, 0, 0, 0, 0, 0, 0, 0], 0));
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
