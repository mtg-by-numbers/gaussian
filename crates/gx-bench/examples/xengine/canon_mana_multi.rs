//! The canonical plan's multi-unit sources (D-XPAR1; CR 605.3a, 601.2g).
//!
//! A source whose offered `{T}` mana abilities each prove one typed amount on
//! this board (`gx_core::control::activate::proved_yield`, the reading the
//! engine's potential takes) and at least one proves two units or more is a
//! multi source: it pays one ability, at that ability's amount, and which one
//! is the plan's choice. The plan runs `plan::best` once for each combination
//! of its multi sources' abilities and keeps the best set by the canonical
//! rank (fewest creature sources, then fewest sources, then the ascending
//! refs), taking the first combination on a tie. Combinations are walked in
//! ascending (source ref, ability index) order, so a tie goes to the lowest
//! ability on the lowest ref, as the pay-minimum search on the other side
//! does. Every table here is a fixed array: a planned window allocates nothing.
//!
//! An ability that can pay nothing of the cost that another ability of the same
//! source can't pay too is left out of the combinations ([`SlotYield::prune`]):
//! that changes neither whether a set of sources pays nor its rank. Which ability
//! each source of the best set uses is then settled over all of them
//! ([`Search::settle`]), so the answer is the one that every combination gives.

use gx_core::control::activate::proved_yield;
use gx_core::control::cast::autopay::plan::{self, Cand as PlanCand, MAX_CANDS, MAX_WORDS};
use gx_core::control::{Ctx, Env};
use gx_prog::spell::{Ability, GENERIC};
use gx_state::event::mana as unit;
use gx_state::journal::NoJournal;
use gx_view::ce::part::Program;

use super::CanonSession;
use super::objects::ABIL_REPEAT;
use super::tap_once::{self, MAX_TAPPERS, Taken, TapOnce, Tapper};
use super::yield_::LinearYield;
use crate::canon_adapter::St;
use crate::canon_state::CountingRng;

/// Most abilities one source may offer to the plan as alternatives.
pub(super) const MAX_ALTS: usize = 16;
/// Most activations of one source a plan with sources that cost mana counts.
const MAX_COPIES: u8 = 4;
/// Most multi sources one window may carry.
const MAX_MULTI: usize = MAX_CANDS;
/// Most combinations of the multi sources' abilities one window may try.
const MAX_COMBOS: u32 = 256;

/// One ability's proved yield: ability index and up to [`MAX_WORDS`] admitted
/// mana words.
#[derive(Clone, Copy)]
struct Alt {
    abil: u8,
    words: [u32; MAX_WORDS],
    len: u8,
    /// How many permanents its activations tap or sacrifice as their cost.
    taps: u8,
}

impl Alt {
    const EMPTY: Self = Self {
        abil: 0,
        words: [0; MAX_WORDS],
        len: 0,
        taps: 0,
    };
}

impl Alt {
    /// Whether it adds exactly the mana words `w`.
    fn makes(&self, w: &[u32]) -> bool {
        self.words[..usize::from(self.len)] == *w
    }

    /// Whether everything of the cost `pips` that this alternative can pay, `b` can pay too, for as many permanents or
    /// fewer: of each kind of unit (CR 106.6) `b` adds as many in all, and as many of each type that a pip asks for.
    fn within(&self, b: &Self, pips: &[u8; 8]) -> bool {
        let type_bits = unit::key(0, 0x0f, 0);
        let count = |a: &Self, kind: u16, t: Option<u8>| {
            let of = a.words[..usize::from(a.len)].iter().filter(|&&w| {
                let k = unit::key_of(w);
                k & !type_bits == kind && t.is_none_or(|t| unit::ty(k) == t)
            });
            of.map(|&w| u32::from(units(w))).sum::<u32>()
        };
        b.taps <= self.taps
            && self.words[..usize::from(self.len)].iter().all(|&w| {
                let (k, t) = (unit::key_of(w), unit::ty(unit::key_of(w)));
                let kind = k & !type_bits;
                let asked = pips[..GENERIC].get(usize::from(t)).is_some_and(|&n| n > 0);
                count(self, kind, None) <= count(b, kind, None)
                    && (!asked || count(self, kind, Some(t)) <= count(b, kind, Some(t)))
            })
    }
}

/// How many units word `w` adds.
fn units(w: u32) -> u8 {
    u8::try_from(unit::count(w)).unwrap_or(u8::MAX)
}

/// The proved yields of one source's offered abilities, kept sorted by ability
/// index.
#[derive(Clone, Copy)]
pub(super) struct SlotYield {
    alts: [Alt; MAX_ALTS],
    n: usize,
    /// Every noted ability proved a yield, and they fit.
    all: bool,
    /// Some noted ability proved two units or more.
    big: bool,
    /// The fewest times a noted ability can pay the objects it takes.
    uses: u8,
    /// The permanents its abilities could tap or sacrifice as their cost.
    pub(super) taken: Taken,
    /// Some ability has `{T}`.
    pub(super) tap: bool,
    /// The abilities that tap the source and keep it, and those that sacrifice
    /// it without a tap, a bit each.
    one_then: (u64, u64),
    /// The alternatives that pay no more than another, a bit each ([`Self::prune`]).
    left_out: u16,
}

impl SlotYield {
    pub(super) const fn new() -> Self {
        Self {
            alts: [Alt::EMPTY; MAX_ALTS],
            n: 0,
            all: true,
            big: false,
            uses: 1,
            taken: Taken::EMPTY,
            tap: false,
            one_then: (0, 0),
            left_out: 0,
        }
    }

    /// Whether ability `abil` is noted.
    pub(super) fn noted(&self, abil: u8) -> bool {
        self.alts[..self.n].iter().any(|a| a.abil == abil)
    }

    /// Whether nothing the source's abilities add pays any of the cost ([`Self::repeat`] dropped each).
    pub(super) fn no_help(&self) -> bool {
        self.all && self.n == 0
    }

    /// Notes whether ability `abil` taps the source and whether it takes it
    /// away (CR 701.21a).
    pub(super) fn legs(&mut self, abil: u8, tap: bool, leaves: bool) {
        let bit = 1u64.checked_shl(u32::from(abil)).unwrap_or(0);
        self.one_then.0 |= if tap && !leaves { bit } else { 0 };
        self.one_then.1 |= if leaves && !tap { bit } else { 0 };
    }

    /// Marks each alternative that can pay no more of the cost `pips` than another one, which takes no more permanents:
    /// of ten equal abilities granted to one source, and of "two mana of one colour" in a colour the cost doesn't ask
    /// for, one is enough. No change without `pips`: a source that costs mana may ask for any colour.
    pub(super) fn prune(&mut self, pips: Option<&[u8; 8]>) {
        let Some(pips) = pips else { return };
        let alts = &self.alts[..self.n];
        for (i, a) in alts.iter().enumerate() {
            let less = alts.iter().enumerate().any(|(k, b)| {
                self.left_out & (1 << k) == 0
                    && k != i
                    && a.within(b, pips)
                    && (k < i || !b.within(a, pips))
            });
            self.left_out |= u16::from(less) << i;
        }
    }

    /// Adds, for each ability that taps the source and each that then
    /// sacrifices it, the two as one alternative (CR 601.2g, 605.1a), as
    /// `repeat_steps` takes them apart. No change without a yield for each.
    pub(super) fn tap_then_sacrifice(&mut self) {
        let has = |m: u64, a: &Alt| m.checked_shr(u32::from(a.abil)).unwrap_or(0) & 1 != 0;
        let (alts, n, (taps, gone)) = (self.alts, self.n, self.one_then);
        if !self.all {
            return;
        }
        for t in alts[..n].iter().filter(|a| has(taps, a)) {
            for s in alts[..n].iter().filter(|a| has(gone, a)) {
                let mut both = Alt {
                    abil: ABIL_REPEAT,
                    ..*t
                };
                let (at, len) = (usize::from(t.len), usize::from(s.len));
                let (Some(to), Some(slot)) =
                    (both.words.get_mut(at..at + len), self.alts.get_mut(self.n))
                else {
                    return;
                };
                to.copy_from_slice(&s.words[..len]);
                both.len += s.len;
                both.taps += s.taps;
                *slot = both;
                self.n += 1;
                self.big = true;
            }
        }
    }

    /// Notes ability `abil` with its proved yield (`None`: it proves none).
    pub(super) fn note(&mut self, abil: u8, y: Option<LinearYield>) {
        let Some(ly) = y else {
            self.all = false;
            return;
        };
        if self.n >= MAX_ALTS {
            // Many abilities granted alike: one that adds what another does for no more permanents is none of its own.
            let made = &ly.words[..usize::from(ly.len)];
            if self.alts.iter().any(|a| a.taps == 0 && a.makes(made)) {
                return;
            }
            if !self.drop_double() {
                self.all = false;
                return;
            }
        }
        self.big |= ly.total >= 2;
        let mut i = self.n;
        while i > 0 && self.alts[i - 1].abil > abil {
            self.alts[i] = self.alts[i - 1];
            i -= 1;
        }
        self.alts[i] = Alt {
            abil,
            words: ly.words,
            len: ly.len,
            taps: 0,
        };
        self.n += 1;
    }

    /// Takes out the last alternative that adds the same as an earlier one and taps as many permanents.
    fn drop_double(&mut self) -> bool {
        let twice = |i: &usize| {
            let a = &self.alts[*i];
            let same = |b: &Alt| b.taps == a.taps && b.makes(&a.words[..usize::from(a.len)]);
            self.alts[..*i].iter().any(same)
        };
        let Some(i) = (0..self.n).rev().find(twice) else {
            return false;
        };
        self.alts.copy_within(i + 1..self.n, i);
        self.n -= 1;
        true
    }

    /// Ability `abil`, just noted, takes objects, can be activated `n` times
    /// and taps or sacrifices `taps` permanents each time.
    pub(super) fn uses(&mut self, abil: u8, n: u8, taps: u8) {
        self.uses = if self.n == 1 { n } else { self.uses.min(n) };
        if let Some(a) = self.alts[..self.n].iter_mut().find(|a| a.abil == abil) {
            a.taps = taps;
        }
    }

    /// The source as one that taps or sacrifices others for its cost, for
    /// candidate `at`. With no alternative for each ability the fewest any takes.
    fn tapper(&self, at: usize) -> Option<Tapper> {
        let mut t = Tapper {
            at,
            taps: [0; MAX_ALTS],
            least: self.alts[..self.n]
                .iter()
                .map(|a| a.taps)
                .min()
                .unwrap_or(0),
            taken: self.taken,
        };
        for (to, a) in t.taps.iter_mut().zip(&self.alts[..self.n]) {
            *to = a.taps;
        }
        t.taps.iter().any(|&n| n > 0).then_some(t)
    }

    /// Adds an alternative for each way to activate the source's abilities two
    /// times or more that the cost `pips` can use, the fewest activations first
    /// (`canon_mana_objects.rs`). No change unless every ability takes objects,
    /// has no `{T}` and proved one type of its own, or without `pips`.
    pub(super) fn repeat(&mut self, pips: Option<&[u8; 8]>) {
        let (Some(pips), true) = (pips, self.uses > 1 && self.all && self.n > 0) else {
            return;
        };
        let mut one = self.alts;
        let mut n = self.n;
        if one[..n].iter().any(|a| a.len != 1) {
            return;
        }
        // What each ability's units can pay: its own type, and for the first
        // one the generic part.
        let mut most = [0u8; MAX_ALTS];
        for (i, (m, a)) in most.iter_mut().zip(&one[..n]).enumerate() {
            let (t, each) = (unit::ty(unit::key_of(a.words[0])), units(a.words[0]));
            let own = pips.get(usize::from(t)).copied().unwrap_or(0);
            let owed = own + if i == 0 { pips[GENERIC] } else { 0 };
            *m = owed.div_ceil(each.max(1));
        }
        // One that can pay nothing here is no alternative at all.
        let mut kept = 0;
        for i in 0..n {
            if most[i] > 0 {
                (one[kept], most[kept]) = (one[i], most[i]);
                kept += 1;
            }
        }
        (n, self.n, self.alts) = (kept, kept, one);
        let total = most[..n].iter().fold(0u8, |s, &m| s.saturating_add(m));
        for k in 2..=self.uses.min(total) {
            let mut count = [0u8; MAX_ALTS];
            self.ways(&one[..n], &most, &mut count, (0, k));
        }
        self.big |= self.n > n;
    }

    /// Beside sources that cost mana (no `pips`), one activation may pay such a
    /// source and the next the cost itself: the candidate just pushed stands
    /// once for each activation, at most [`MAX_COPIES`] times.
    pub(super) fn copies(
        &self,
        pips: Option<&[u8; 8]>,
        out: &mut [PlanCand; MAX_CANDS],
        n: &mut usize,
    ) {
        if pips.is_some() || !self.all || self.n == 0 || self.big {
            return;
        }
        for _ in 1..self.uses.min(MAX_COPIES) {
            let Some(&last) = n.checked_sub(1).and_then(|i| out.get(i)) else {
                return;
            };
            let Some(to) = out.get_mut(*n) else { return };
            (*to, *n) = (last, *n + 1);
        }
    }

    /// Pushes one alternative for each way to give abilities `at` and on the
    /// `left` activations that are still to be placed.
    fn ways(
        &mut self,
        one: &[Alt],
        most: &[u8; MAX_ALTS],
        count: &mut [u8; MAX_ALTS],
        (at, left): (usize, u8),
    ) {
        if left > 0 {
            let Some(&m) = most[..one.len()].get(at) else {
                return;
            };
            for c in (0..=left.min(m)).rev() {
                count[at] = c;
                self.ways(one, most, count, (at + 1, left - c));
            }
            count[at] = 0;
            return;
        }
        let mut alt = Alt {
            abil: ABIL_REPEAT,
            ..Alt::EMPTY
        };
        for (a, &c) in one.iter().zip(&*count).filter(|&(_, &c)| c > 0) {
            let (Some(w), units) = (
                alt.words.get_mut(usize::from(alt.len)),
                units(a.words[0]).saturating_mul(c),
            ) else {
                return;
            };
            *w = unit::word(unit::key_of(a.words[0]), units);
            alt.len += 1;
            alt.taps = alt.taps.saturating_add(a.taps.saturating_mul(c));
        }
        if let Some(slot) = self.alts.get_mut(self.n) {
            *slot = alt;
            self.n += 1;
        }
    }

    /// Whether every noted ability proved one yield.
    pub(super) const fn all_proved(&self) -> bool {
        self.all && self.n > 0
    }

    /// Whether the plan reads this source from its proved yields, not as the
    /// one unit each ability guarantees.
    pub(super) const fn proved(&self) -> bool {
        self.all && self.big && self.n > 0
    }
}

/// The multi sources of one window: where each one's candidate sits and the
/// candidate each of its abilities makes.
pub(super) struct Multi {
    n: usize,
    at: [usize; MAX_MULTI],
    na: [usize; MAX_MULTI],
    cand: [[PlanCand; MAX_ALTS]; MAX_MULTI],
    /// The alternatives the combinations leave out, a bit each.
    left_out: [u16; MAX_MULTI],
    combos: u32,
    /// The sources that tap other permanents as their cost, by candidate.
    pub(super) tappers: [Option<Tapper>; MAX_TAPPERS],
    /// The candidates that stay untapped when they make mana, a bit each.
    idle: u32,
    /// More multi sources or combinations than the plan tries.
    pub(super) over: bool,
}

impl Multi {
    pub(super) const fn new() -> Self {
        Self {
            n: 0,
            at: [0; MAX_MULTI],
            na: [0; MAX_MULTI],
            cand: [[PlanCand::EMPTY; MAX_ALTS]; MAX_MULTI],
            left_out: [0; MAX_MULTI],
            combos: 1,
            tappers: [None; MAX_TAPPERS],
            idle: 0,
            over: false,
        }
    }
}

impl Multi {
    pub(super) const fn combo_count(&self) -> u32 {
        self.combos
    }

    pub(super) fn instantiate(&self, combo: u32, cands: &mut [PlanCand]) {
        let pick = self.pick(combo, &self.order(cands)[..self.n]);
        self.set(&pick, cands);
    }

    /// The multi sources by ascending ref.
    fn order(&self, cands: &[PlanCand]) -> [usize; MAX_MULTI] {
        let mut order = [0; MAX_MULTI];
        for (i, o) in order.iter_mut().enumerate() {
            *o = i;
        }
        order[..self.n].sort_unstable_by_key(|&i| cands[self.at[i]].key);
        order
    }

    /// The alternatives of multi source `i` that the combinations hold.
    fn kept(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        (0..self.na[i]).filter(move |&a| self.left_out[i] & (1 << a) == 0)
    }

    /// The alternative of each multi source in combination `combo`: the first
    /// of `order` is the slowest digit.
    fn pick(&self, combo: u32, order: &[usize]) -> [usize; MAX_MULTI] {
        let (mut rem, mut pick) = (combo as usize, [0; MAX_MULTI]);
        for &i in order.iter().rev() {
            let n = self.kept(i).count().max(1);
            pick[i] = self.kept(i).nth(rem % n).unwrap_or(0);
            rem /= n;
        }
        pick
    }

    fn set(&self, pick: &[usize; MAX_MULTI], cands: &mut [PlanCand]) {
        for (i, &a) in pick[..self.n].iter().enumerate() {
            cands[self.at[i]] = self.cand[i][a];
        }
    }

    /// Notes candidate `at`, read from `y`: whether it taps itself, and what
    /// else it taps. More tappers than fit are not checked.
    pub(super) fn note_taps(&mut self, at: usize, y: &SlotYield) {
        self.idle |= u32::from(!y.tap) << at;
        if let Some(t) = y.tapper(at)
            && let Some(to) = self.tappers.iter_mut().find(|t| t.is_none())
        {
            *to = Some(t);
        }
    }

    /// Whether candidate `at` is itself tapped when it is chosen.
    pub(super) const fn taps_itself(&self, at: usize) -> bool {
        self.idle & (1 << at) == 0
    }

    /// Whether candidate `at` makes its mana by tapping or giving up other permanents: one that could be tapped for
    /// convoke instead then does more than its own mana.
    pub(super) fn taps_others(&self, at: usize) -> bool {
        self.tappers.iter().flatten().any(|t| t.at == at)
    }

    /// How many permanents each tapper taps with the alternatives of `pick`.
    fn needs(&self, pick: &[usize; MAX_MULTI]) -> [u8; MAX_TAPPERS] {
        let mut out = [0; MAX_TAPPERS];
        for (to, t) in out.iter_mut().zip(self.tappers.iter().flatten()) {
            *to = match self.at[..self.n].iter().position(|&at| at == t.at) {
                // An alternative way to pay (`push_alt`) is not in the list.
                Some(i) => t.taps.get(pick[i]).copied().unwrap_or(0),
                None => t.least,
            };
        }
        out
    }

    pub(super) fn contains(&self, idx: usize) -> bool {
        self.at[..self.n].contains(&idx)
    }

    pub(super) fn push_alt(&mut self, idx: usize, base: PlanCand, alt: PlanCand) {
        if let Some(m) = self.at[..self.n].iter().position(|&a| a == idx) {
            let old = self.na[m];
            let kept = self.kept(m).count() as u32;
            let next = (self.combos / kept).saturating_mul(kept + 1);
            if old >= MAX_ALTS || next > MAX_COMBOS {
                self.over = true;
            } else {
                (self.cand[m][old], self.na[m], self.combos) = (alt, old + 1, next);
            }
        } else if self.n >= MAX_MULTI || self.combos.saturating_mul(2) > MAX_COMBOS {
            self.over = true;
        } else {
            let m = self.n;
            (self.at[m], self.na[m], self.cand[m][0], self.cand[m][1]) = (idx, 2, base, alt);
            (self.n, self.combos) = (m + 1, self.combos * 2);
            // One candidate stood for every way to tap others; the new way taps none.
            for t in self.tappers.iter_mut().flatten().filter(|t| t.at == idx) {
                t.taps = [0; MAX_ALTS];
                t.taps[0] = t.least;
            }
        }
    }
}

/// How good a chosen set is: the canonical rank, lower is better.
#[derive(Clone, Copy)]
pub(super) struct Rank {
    creatures: usize,
    n: usize,
    refs: [u32; MAX_CANDS],
}

impl Rank {
    pub(super) fn of(cands: &[PlanCand], chosen: &[bool]) -> Self {
        let mut r = Self {
            creatures: 0,
            n: 0,
            refs: [0; MAX_CANDS],
        };
        for (c, _) in cands.iter().zip(chosen).filter(|&(_, &on)| on) {
            r.creatures += usize::from(c.creature);
            let mut i = r.n;
            while i > 0 && r.refs[i - 1] > c.key {
                r.refs[i] = r.refs[i - 1];
                i -= 1;
            }
            r.refs[i] = c.key;
            r.n += 1;
        }
        r
    }

    pub(super) fn better_than(&self, o: &Self) -> bool {
        (self.creatures, self.n, &self.refs[..self.n]) < (o.creatures, o.n, &o.refs[..o.n])
    }
}

/// The canonical paying subset of `cands` over every combination of `multi`'s
/// abilities: leaves the winning combination's candidates in `cands` and its
/// set in `chosen`, and returns the set's size, as [`plan::best`] does. No set
/// taps or sacrifices a permanent twice (`canon_mana_tap_once.rs`).
pub(super) fn best_over(
    pool: &[u32; unit::CELLS],
    pips: &[u8; 8],
    cands: &mut [PlanCand],
    chosen: &mut [bool],
    multi: &Multi,
    admit: u128,
) -> Option<usize> {
    if multi.n == 0 && multi.tappers[0].is_none() {
        return plan::best_admit(pool, pips, cands, admit, chosen);
    }
    let order = multi.order(cands);
    let mut search = Search {
        pay: (pool, pips, admit),
        multi,
        order: &order[..multi.n],
        tries: tap_once::MAX_TRIES,
    };
    let (k, pick, set) = search.best(cands)?;
    let pick = search.settle(cands, &set[..cands.len()], pick);
    multi.set(&pick, cands);
    chosen.copy_from_slice(&set[..cands.len()]);
    Some(k)
}

/// The search over the combinations of one window.
struct Search<'a> {
    pay: (&'a [u32; unit::CELLS], &'a [u8; 8], u128),
    multi: &'a Multi,
    order: &'a [usize],
    tries: u32,
}

impl Search<'_> {
    /// The best set of `cands` with the alternatives of `pick`, if it is better than `bound`.
    fn one(
        &mut self,
        cands: &mut [PlanCand],
        pick: &[usize; MAX_MULTI],
        bound: Option<Rank>,
    ) -> Option<(Rank, usize, [bool; MAX_CANDS])> {
        self.multi.set(pick, cands);
        let mut search = TapOnce {
            pay: self.pay,
            multi: self.multi,
            need: self.multi.needs(pick),
            bound,
            found: None,
            tries: &mut self.tries,
        };
        search.run(cands);
        search.found
    }

    /// The first combination with a set of the best rank: the set's size, the combination and the set.
    fn best(
        &mut self,
        cands: &mut [PlanCand],
    ) -> Option<(usize, [usize; MAX_MULTI], [bool; MAX_CANDS])> {
        let (mut bound, mut best) = (None, None);
        for combo in 0..self.multi.combos {
            let pick = self.multi.pick(combo, self.order);
            if let Some((rank, k, set)) = self.one(cands, &pick, bound) {
                (bound, best) = (Some(rank), Some((k, pick, set)));
            }
        }
        best
    }

    /// The first combination of all alternatives, those left out too, with which the sources of `set` pay: for each
    /// source of the set in turn the lowest alternative that the later ones can still complete. A source outside the
    /// set stands at its first. `pick` is a combination that pays.
    fn settle(
        &mut self,
        cands: &[PlanCand],
        set: &[bool],
        mut pick: [usize; MAX_MULTI],
    ) -> [usize; MAX_MULTI] {
        let multi = self.multi;
        for (i, p) in pick[..multi.n].iter_mut().enumerate() {
            *p = if set[multi.at[i]] { *p } else { 0 };
        }
        if multi.left_out == [0; MAX_MULTI] {
            return pick;
        }
        let mut only = [PlanCand::EMPTY; MAX_CANDS];
        for (at, &i) in self
            .order
            .iter()
            .enumerate()
            .filter(|&(_, &i)| set[multi.at[i]])
        {
            for alt in 0..pick[i] {
                let done = (0..multi.combos).find_map(|combo| {
                    let mut p = multi.pick(combo, self.order);
                    for &earlier in &self.order[..at] {
                        p[earlier] = pick[earlier];
                    }
                    p[i] = alt;
                    only[..cands.len()].copy_from_slice(cands);
                    multi.set(&p, &mut only[..cands.len()]);
                    for (c, _) in only.iter_mut().zip(set).filter(|&(_, &on)| !on) {
                        *c = PlanCand::EMPTY;
                    }
                    let mut search = TapOnce {
                        pay: self.pay,
                        multi,
                        need: multi.needs(&p),
                        bound: None,
                        found: None,
                        tries: &mut self.tries,
                    };
                    search.run(&mut only[..cands.len()]);
                    (search.found?.2[..set.len()] == *set).then_some(p)
                });
                if let Some(p) = done {
                    for &m in self.order.iter().filter(|&&m| set[multi.at[m]]) {
                        pick[m] = p[m];
                    }
                    break;
                }
            }
        }
        pick
    }
}

impl<P: Program> CanonSession<'_, P> {
    /// What `ab`, an ability of the permanent in `slot`, is guaranteed to add
    /// for `seat` on this board (CR 605.3a), read as the engine's potential
    /// reads it.
    pub(super) fn proved(&mut self, seat: u8, slot: u16, ab: &Ability<'_>) -> Option<(u16, u8)> {
        let mut env = Env::new(&mut self.rng, self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(self.g, self.d, &mut log, &mut env);
        proved_yield(&mut cx, seat, slot, ab)
    }

    /// Pushes the candidate of a source read from its proved yields: the one
    /// it has when it has one ability, else a placeholder for `multi` to fill
    /// with each ability in turn.
    pub(super) fn push_proved(
        &mut self,
        slot: u16,
        y: &SlotYield,
        out: &mut [PlanCand; MAX_CANDS],
        n: &mut usize,
        multi: &mut Multi,
    ) -> Option<()> {
        let obj_ref = self.refs.ref_of(self.g, slot)?;
        let creature = self.slot_is_creature(slot);
        let mut cands = [PlanCand::EMPTY; MAX_ALTS];
        for (c, alt) in cands.iter_mut().zip(&y.alts[..y.n]) {
            *c = PlanCand::fixed(
                u32::from(obj_ref),
                creature,
                &alt.words[..usize::from(alt.len)],
                alt.abil,
            )?;
        }
        *out.get_mut(*n)? = cands[0];
        multi.note_taps(*n, y);
        if y.n > 1 {
            let kept = y.n as u32 - y.left_out.count_ones();
            if multi.n >= MAX_MULTI || multi.combos.saturating_mul(kept) > MAX_COMBOS {
                multi.over = true;
            } else {
                multi.at[multi.n] = *n;
                multi.na[multi.n] = y.n;
                multi.cand[multi.n] = cands;
                multi.left_out[multi.n] = y.left_out;
                multi.n += 1;
                multi.combos *= kept;
            }
        }
        *n += 1;
        Some(())
    }
}

#[cfg(test)]
#[path = "canon_mana_multi_tests.rs"]
mod tests;
