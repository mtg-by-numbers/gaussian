//! `gx-core::mana::coupled`: mana abilities whose own cost includes mana
//! (CR 605.1a, 601.2g, 605.3a, 601.2h), as a seat's supply holds them.
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! A mana ability is one that could add mana whatever its cost (CR 605.1a), and the caster may
//! activate one while paying (601.2g, 605.3a), paying its mana cost from mana the other sources
//! make. Such a source is not a unit of the supply but a conversion: some of the other units go
//! into its cost and its yield comes out. [`Coupled`] holds those sources (a `{T}` ability with up
//! to [`COUPLED_WORDS`] constant `ADD_MANA` words, or one bundle of more types as a [`BUNDLE_PAIR`]
//! of it twice, and no cost part past mana and `{T}`), with the
//! one word its source adds through a cost-free `{T}` mana ability instead (CR 605.3a: one `{T}`
//! pays one of them), and [`pays`] decides a cost the plain supply cannot pay by trying each
//! number of activations of each, and each way to pay their costs from the supply's cells and
//! flexible units, then the exact matching on what is left plus the yields; an activation first
//! takes that cost-free word out of the supply, so a source never adds both nor pays its own cost.
//! An entry of no mana cost whose ability taps another permanent (CR 601.2h, 118.10) forfeits that
//! permanent's own unit too ([`Coupled::push_pair`]): the two units, or the one its ability adds.
//! Exact within its limits, which only ever refuse: a yield pays the cost being paid and never
//! another such ability's cost, a unit restricted to anything but the abilities its source meets
//! pays no such cost (a source of several alternatives pays it with one unit of one alternative,
//! the rest of that alternative lost), and a search past [`BUDGET`] steps answers false. Fixed arrays, no
//! allocation (D2).

use gx_prog::spell::{GENERIC, Pips};
use gx_state::event::mana;

use super::{FLEX, GROUPS, Supply, TYPE_BITS, accepts, pays_base, pip_of, type_mask};
use super::{flex, multi};
use crate::cost::{PipCost, WidePips};

mod cost;
pub use cost::COST_ADMIT;
pub(crate) use cost::{pays_cost, tap_forfeit, tap_pay_key};
mod tap;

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
    /// (CR 605.3a); 0 for a source with no such ability. A pair entry's
    /// ([`Coupled::push_pair`]) may be a [`flex_word`] of one unit: the one
    /// unit its several cost-free `{T}` abilities were counted as.
    pub free: [u32; COUPLED],
    /// Each entry's second forfeited word: the units of the permanent its
    /// ability's cost taps, counted as that permanent's own mana and taken
    /// out with it (CR 601.2h, 118.10; [`Coupled::push_pair`]), or what the
    /// ability whose cost sacrificed a source that sacrifices itself added
    /// (CR 118.3: the source feeds that cost or its own); 0 for none.
    /// A cell word of one or more units, or a [`flex_word`] of one unit.
    pub helper: [u32; COUPLED],
    /// Identical sources in each entry.
    pub count: [u8; COUPLED],
    /// The other half of a hybrid symbol in each entry's cost
    /// ([`half_word`], CR 107.4e); 0 for none.
    pub half: [u8; COUPLED],
    /// The subtype classes (64 to 127) each entry's source admits as an ability
    /// (the high half of the `admit` mask of its activation, CR 106.6): which
    /// restricted units may pay its cost beside the [`COST_ADMIT`] classes.
    pub pays: [u64; COUPLED],
    /// The ability uses of its card types each entry's source admits, bit `c`
    /// for use code `c` (1 to 7): the card-type classes (1 to 63) whose
    /// ability use is among them may pay its cost too.
    pub uses: [u8; COUPLED],
}

/// The [`Coupled::half`] of two costs that differ in one typed pip: `cost`
/// pays its low four bits' type where `other` pays the type one less than its
/// high ones. 0 where they differ in any other way.
pub(crate) fn half_word(cost: &Pips, other: &Pips) -> u8 {
    let mut out = [0u8; 2];
    for (t, (&a, &b)) in (0u8..).zip(cost.iter().zip(other)) {
        let of = match (a == b, usize::from(t) < mana::TYPES) {
            (true, _) => continue,
            (false, true) if a == b + 1 => 0,
            (false, true) if b == a + 1 => 1,
            _ => return 0,
        };
        match out.get_mut(of) {
            Some(h) if *h == 0 => *h = t + 1,
            _ => return 0,
        }
    }
    match out {
        [a, b] if a > 0 && b > 0 => (a - 1) | b << 4,
        _ => 0,
    }
}

/// `cost` with its hybrid symbol paid by the other half.
fn other_half(cost: &Pips, half: u8) -> Option<Pips> {
    let mut out = *cost;
    let to = usize::from(half >> 4).checked_sub(1)?;
    let from = out.get_mut(usize::from(half & 0xf))?;
    *from = from.checked_sub(1)?;
    *out.get_mut(to)? += 1;
    Some(out)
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

/// An entry whose two words are two whole bundles to choose between, not a sum
/// (CR 106.1, 605.1a: one ability per bundle): bit 31 of `words[0]`, each
/// bundle the count of each type in four bits ([`bundle_pair`]).
pub(crate) const BUNDLE_PAIR: u32 = 1 << 31;

/// The two bundles `a` and `b` (units of each type, at most 15) of keys with
/// the attribute nibble of `rest` (bits 12 to 15) and no class, as one entry's
/// words, in a fixed order so equal sets compare equal: the attribute is
/// bits 24 to 27 of the second word.
pub(crate) fn bundle_pair(
    rest: u16,
    a: [u8; mana::TYPES],
    b: [u8; mana::TYPES],
) -> [u32; COUPLED_WORDS] {
    let pack = |v: [u8; mana::TYPES]| {
        v.iter()
            .enumerate()
            .fold(0u32, |m, (t, &n)| m | u32::from(n & 0xf) << (4 * t))
    };
    let (x, y) = (pack(a), pack(b));
    [
        x.min(y) | BUNDLE_PAIR,
        x.max(y) | u32::from(rest >> 12) << 24,
    ]
}

/// The key attribute and the bundles of a [`BUNDLE_PAIR`] entry's words, as
/// counts per type.
fn bundles_of(ws: [u32; COUPLED_WORDS]) -> (u8, [[u8; mana::TYPES]; 2]) {
    let unpack = |w: u32| {
        let mut v = [0u8; mana::TYPES];
        for (t, n) in v.iter_mut().enumerate() {
            *n = (w >> (4 * t)) as u8 & 0xf;
        }
        v
    };
    (
        (ws[1] >> 24) as u8 & 0xf,
        [unpack(ws[0] & 0x00ff_ffff), unpack(ws[1] & 0x00ff_ffff)],
    )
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
            helper: [0; COUPLED],
            count: [0; COUPLED],
            half: [0; COUPLED],
            pays: [0; COUPLED],
            uses: [0; COUPLED],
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
        self.push_entry((cost, 0), words, free, 1)
    }

    /// Adds a coupled entry with forfeited `free` word and activation budget
    /// `count` (`1..255` or [`REPEAT`]); its cost comes with its [`Self::half`].
    pub fn push_entry(
        &mut self,
        ch: (Pips, u8),
        words: [u32; COUPLED_WORDS],
        free: u32,
        count: u8,
    ) -> bool {
        self.push_for(ch, words, ([free, 0], count), 0)
    }

    /// [`push_entry`](Self::push_entry) for a source that admits the classes
    /// `pays` (a source's `admit` mask) as an ability; entries merge only
    /// when the classes it keeps are equal too. `forfeits` is its free word
    /// and its [`Self::helper`] word (0: none).
    pub fn push_for(
        &mut self,
        ch: (Pips, u8),
        words: [u32; COUPLED_WORDS],
        (forfeits, count): ([u32; 2], u8),
        pays: u128,
    ) -> bool {
        self.push_at(ch, words, (forfeits, count), pays)
    }

    /// Adds one source whose `{T}` adds its cost-free word `free` (0: none)
    /// or, tapping another permanent whose own units are `helper`, adds
    /// `word` instead (CR 601.2h, 118.10, 605.3a): an entry of no mana cost
    /// that forfeits both. Each forfeit is a cell word, or a [`flex_word`] of
    /// one unit. `false` when full.
    pub(crate) fn push_pair(&mut self, word: u32, free: u32, helper: u32) -> bool {
        self.push_at(([0; 8], 0), [word, 0], ([free, helper], 1), 0)
    }

    fn push_at(
        &mut self,
        (cost, half): (Pips, u8),
        mut words: [u32; COUPLED_WORDS],
        ([free, helper], count): ([u32; 2], u8),
        pays: u128,
    ) -> bool {
        if count == 0 {
            return true;
        }
        // The ability uses are the classes of the first row, spell use 0.
        let (pays, uses) = ((pays >> 64) as u64, (pays & 0xfe) as u8);
        let [a, b] = words;
        if a == 0 {
            words = [b, 0];
        } else if b != 0 && a & BUNDLE_PAIR == 0 {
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
        let same = |s: &Self, i: &usize| {
            let key = (s.cost.get(*i), s.words.get(*i), s.free.get(*i));
            key == (Some(&cost), Some(&words), Some(&free))
                && s.helper.get(*i) == Some(&helper)
                && s.half.get(*i) == Some(&half)
                && s.pays.get(*i) == Some(&pays)
                && s.uses.get(*i) == Some(&uses)
        };
        if let Some(i) = (0..n).find(|i| same(self, i)) {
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
        match (
            self.cost.get_mut(n),
            self.words.get_mut(n),
            self.free.get_mut(n),
            self.helper.get_mut(n),
            self.count.get_mut(n),
            self.half.get_mut(n),
            (self.pays.get_mut(n), self.uses.get_mut(n)),
        ) {
            (Some(c), Some(w), Some(f), Some(e), Some(k), Some(h), (Some(a), Some(u))) => {
                (*c, *w, *f, *e, *k, *h) = (cost, words, free, helper, count, half);
                (*a, *u) = (pays, uses);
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
        let entries = entries.zip(&self.helper);
        for ((((c, ws), &f), &e), &k) in entries.zip(&self.count).take(n) {
            // A forfeited word's units are bits 16 to 23: a flexible or tap-pay
            // word keeps its mask above them.
            let units = |w: u32| {
                if gx_state::mutant::on("coupled-forfeit-mask-counted") {
                    u32::from(mana::count(w))
                } else {
                    (w >> 16) & 0xff
                }
            };
            let paid: u32 = c.iter().map(|&p| u32::from(p)).sum::<u32>() + units(f) + units(e);
            let added: u32 = if ws[0] & BUNDLE_PAIR != 0 {
                bundles_of(*ws)
                    .1
                    .iter()
                    .map(|v| v.iter().map(|&n| u32::from(n)).sum())
                    .max()
                    .unwrap_or(0)
            } else {
                ws.iter().map(|&w| (w >> 16) & 0xff).sum()
            };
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
        if ws[0] & BUNDLE_PAIR != 0 {
            // A bundle (as both halves of a pair): one plain word per type it holds.
            let (attr, [v, _]) = bundles_of(ws);
            for (t, &n) in (0u8..).zip(&v).filter(|(_, n)| **n > 0) {
                super::merge(&mut self.0, mana::word(mana::key(0, t, attr), n));
            }
        } else if m != 0 {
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
    search(s, pips, admit).0
}

/// [`pays`], and the search steps it took: none when [`refuted`] decides.
fn search(s: &Supply, pips: &WidePips, admit: u128) -> (bool, u32) {
    if refuted(s, pips, admit) {
        return (false, 0);
    }
    let (base, mut search) = Search::new(s, pips, admit);
    let st = (&base, &Yields::EMPTY, &Yields::EMPTY, s.coupled.count);
    let ok = search.entry((0, 1), 0, st, false);
    (ok, BUDGET - search.budget)
}

/// Whether no activation of the coupled sources can make `s` pay `pips`, by
/// two tests that are each cheaper than one step of the search.
///
/// # Why it is exact
///
/// It only ever says what the search would find. Every pip takes one unit, and
/// [`Supply::units`] is at least what any choice of activations leaves. And a
/// supply that has every yield at no cost, with nothing forfeited, holds all
/// that the search could hold at any of its ends: if that does not pay, paying
/// being monotone in the supply, none of them does. A source is given at most
/// once a pip, since a payment uses no more of its yields; a colour choice of
/// several units of one type is given as units chosen one by one. A supply that
/// may have dropped a unit (no cell left empty, no room for a bucket) decides
/// nothing.
fn refuted(s: &Supply, pips: &WidePips, admit: u128) -> bool {
    let need = pips.typed.iter().map(|&p| u32::from(p)).sum::<u32>() + u32::from(pips.generic);
    if s.units() < need {
        return true;
    }
    let Ok(each) = u8::try_from(need) else {
        return false;
    };
    let mut all = Yields::EMPTY;
    let n = usize::from(s.coupled.len).min(COUPLED);
    for (&ws, &k) in s.coupled.words.iter().zip(&s.coupled.count).take(n) {
        let mut ws = ws;
        if (ws[0] >> 24) as u8 & TYPE_BITS != 0 {
            ws[0] |= INDEPENDENT;
        }
        // `REPEAT` is the largest count, so it is capped like any other.
        for _ in 0..k.min(each) {
            if ws[0] & BUNDLE_PAIR == 0 {
                all.add(ws);
                continue;
            }
            // Either bundle: every type at the larger of its two counts.
            let (attr, [x, y]) = bundles_of(ws);
            for t in 0..mana::TYPES {
                let n = x.get(t).copied().max(y.get(t).copied()).unwrap_or(0);
                all.add([mana::word(mana::key(0, t as u8, attr), n), 0]);
            }
        }
    }
    let mut free = *s;
    free.coupled.len = 0;
    all.apply(&mut free)
        && free.cells.iter().any(|&c| mana::count(c) == 0)
        && !pays_base(&free, pips, admit)
}

/// The card-type classes (1 to 63) whose ability use is among `uses` (bit `c`
/// for use code `c`): the class of spell use `s` and ability use `c` is
/// `s << 3 | c`, so each code is one column of eight.
fn use_classes(uses: u8) -> u64 {
    (0..8).fold(0u64, |m, c| {
        m | (u64::from(uses >> c & 1) * (0x0101_0101_0101_0101 << c))
    })
}

type After<'a> = (&'a Pips, &'a [u32; mana::CELLS]);

/// Whether `s` pays `a`'s cost then, with its units, pays `p` (CR 601.2g).
/// `own` is the classes the cost's source admits ([`COST_ADMIT`] and its own
/// subtype classes, CR 106.6): the units that may pay that cost.
pub(crate) fn pays_after(
    s: &Supply,
    a: After,
    p: &impl PipCost,
    (admit, own): (u128, u128),
) -> bool {
    try_after(s, a, p, (admit, own)) == Some(true)
}

/// [`pays_after`]; `None`, which proves nothing, when the search ran out of steps.
pub(crate) fn try_after(
    s: &Supply,
    a: After,
    p: &impl PipCost,
    (admit, own): (u128, u128),
) -> Option<bool> {
    try_after_yields(
        s,
        (a.0, Yields(*a.1, [(0, 0, 0); COUPLED], 0)),
        p,
        (admit, own),
    )
}

/// [`pays_after`] for an ability whose yield is, besides its cells, coupled
/// entry words (a [`flex_word`], with [`INDEPENDENT`] for units each picked on
/// their own, CR 106.1).
pub(crate) fn pays_after_words(
    s: &Supply,
    (cost, cells, words): (&Pips, &[u32; mana::CELLS], [u32; COUPLED_WORDS]),
    p: &impl PipCost,
    (admit, own): (u128, u128),
) -> bool {
    let mut cur = Yields(*cells, [(0, 0, 0); COUPLED], 0);
    cur.add(words);
    try_after_yields(s, (cost, cur), p, (admit, own)) == Some(true)
}

fn try_after_yields(
    s: &Supply,
    (cost, cur): (&Pips, Yields),
    p: &impl PipCost,
    (admit, own): (u128, u128),
) -> Option<bool> {
    let pips = p.wide();
    let (base, mut search) = Search::new(s, &pips, admit);
    search.after = own;
    let st = (&base, &Yields::EMPTY, &cur, s.coupled.count);
    let ok = search.cost((usize::MAX, 0), st, *cost, 0, None);
    (ok || search.budget > 0).then_some(ok)
}

/// One search over the coupled entries of a supply.
struct Search<'a> {
    c: &'a Coupled,
    pips: &'a WidePips,
    admit: u128,
    budget: u32,
    /// The classes whose units pay the cost of the ability the search begins
    /// with ([`try_after`]); [`COST_ADMIT`] for a coupled entry's own cost.
    after: u128,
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
            after: COST_ADMIT,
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
        for &h in self.c.half.iter().filter(|&&h| h > 0) {
            want |= 1u8 << (h >> 4) >> 1;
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
        if ws[0] & BUNDLE_PAIR != 0 {
            let (attr, [x, y]) = bundles_of(ws);
            let rest = u16::from(attr) << 12;
            (out[0], out[1]) = (bundle_pair(rest, x, x), bundle_pair(rest, y, y));
            return (out, 1 + usize::from(x != y));
        }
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
            && let Some(rest) = forfeit(&rest, self.c.helper.get(i).copied().unwrap_or(0))
        {
            let mut nl = left;
            if let Some(l) = nl.get_mut(i) {
                *l -= u8::from(*l != REPEAT);
            }
            let (alts, len) = self.alts(ws);
            let other = other_half(&cost, self.c.half.get(i).copied().unwrap_or(0));
            return alts.iter().take(len).any(|&w| {
                let mut nc = *cur;
                nc.add(w);
                let st = (&rest, avail, &nc, nl);
                self.cost((i, passes), st, cost, min_first, None)
                    || other.is_some_and(|c| self.cost((i, passes), st, c, min_first, None))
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
        // The classes the source being paid for admits (CR 106.6); the cost
        // of the ability a payment follows ([`try_after`]) has its own.
        let pay = self
            .c
            .pays
            .get(step.0)
            .zip(self.c.uses.get(step.0))
            .filter(|_| !gx_state::mutant::on("coupled-cost-source-mask-ignored"))
            .map_or(self.after, |(&hi, &uses)| {
                COST_ADMIT | u128::from(hi) << 64 | u128::from(use_classes(uses))
            });
        let sn = mana::CELLS + usize::from(sup.flex.len).min(FLEX) + multi_nodes(sup);
        let ex = usize::from(!avail.empty()) * (mana::CELLS + usize::from(avail.2).min(COUPLED));
        for node in from..sn + ex {
            if self.budget == 0 {
                return false;
            }
            let next_from = if same { node } else { 0 };
            let next_first = first.or(Some(node));
            if let Some((ns, na)) = take_any(sup, avail, (sn, node), (g, pay))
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
/// instead), or the helper unit [`Coupled::helper`] names (a cell word or one
/// flexible unit), or None when the supply no longer holds it. Units of one
/// key are fungible, so which source's unit leaves does not matter.
fn forfeit(sup: &Supply, w: u32) -> Option<Supply> {
    let n = mana::count(w);
    if n == 0 {
        return Some(*sup);
    }
    let key = mana::key_of(w);
    if w >> 24 != 0 && mana::ty(key) == mana::NO_TYPE {
        // A helper's flexible unit ([`flex_word`]).
        let mut out = *sup;
        return out
            .flex
            .remove_one(key, (w >> 24) as u8 & TYPE_BITS)
            .then_some(out);
    }
    if w >> 24 != 0 {
        return tap::forfeit_tap(sup, w);
    }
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
    (sn, node): (usize, usize),
    (g, pay): (usize, u128),
) -> Option<(Supply, Yields)> {
    if node < sn {
        return take(sup, node, (g, pay)).map(|s| (s, *avail));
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
fn take(sup: &Supply, node: usize, (g, pay): (usize, u128)) -> Option<Supply> {
    let mut out = *sup;
    if node < mana::CELLS {
        let c = out.cells.get_mut(node)?;
        let (key, n) = (mana::key_of(*c), mana::count(*c));
        if n == 0 || !pays_cost(key, pay) || !accepts(g, key, type_mask(key)) {
            return None;
        }
        *c = u32::from(key) | u32::from(n - 1) << 16;
        return Some(out);
    }
    let b = node - mana::CELLS;
    let fl = usize::from(out.flex.len).min(FLEX);
    if b >= fl {
        return take_multi(&mut out, b - fl, (g, pay)).then_some(out);
    }
    let key = *out.flex.keys.get(b)?;
    let raw = *out.flex.masks.get(b)?;
    let mask = raw & TYPE_BITS;
    let n = out.flex.counts.get_mut(b)?;
    if *n == 0
        || mask == 0
        || cost::refuses(raw & flex::TAP != 0)
        || !pays_cost(key, pay)
        || !accepts(g, key, mask)
    {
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
/// alternatives holds a unit that pays a pip of group `g` and that `pay`
/// admits (CR 605.3a: the source's one `{T}` makes that alternative, and the
/// cost is paid with one of its units, the others lost; CR 106.6: a unit
/// restricted to a use the paid-for ability does not meet is not one that
/// pays, so a land with a restricted second ability still pays with its plain
/// one).
fn take_multi(out: &mut Supply, b: usize, (g, pay): (usize, u128)) -> bool {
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
            (a == 1 || a > 1 && !gx_state::mutant::on("coupled-cost-one-unit-alts"))
                && pays_cost(k, pay)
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
mod tests;
