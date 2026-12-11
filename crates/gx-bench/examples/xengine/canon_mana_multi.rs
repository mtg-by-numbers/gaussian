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

use gx_core::control::activate::proved_yield;
use gx_core::control::cast::autopay::plan::{self, Cand as PlanCand, MAX_CANDS, MAX_WORDS};
use gx_core::control::{Ctx, Env};
use gx_prog::spell::Ability;
use gx_state::event::mana as unit;
use gx_state::journal::NoJournal;
use gx_view::ce::part::Program;

use super::CanonSession;
use super::yield_::LinearYield;
use crate::canon_adapter::St;
use crate::canon_state::CountingRng;

/// Most abilities one source may offer to the plan as alternatives.
pub(super) const MAX_ALTS: usize = 8;
/// Most multi sources one window may carry.
const MAX_MULTI: usize = 8;
/// Most combinations of the multi sources' abilities one window may try.
const MAX_COMBOS: u32 = 256;

/// One ability's proved yield: ability index and up to [`MAX_WORDS`] admitted
/// mana words.
#[derive(Clone, Copy)]
struct Alt {
    abil: u8,
    words: [u32; MAX_WORDS],
    len: u8,
}

impl Alt {
    const EMPTY: Self = Self {
        abil: 0,
        words: [0; MAX_WORDS],
        len: 0,
    };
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
}

impl SlotYield {
    pub(super) const fn new() -> Self {
        Self {
            alts: [Alt::EMPTY; MAX_ALTS],
            n: 0,
            all: true,
            big: false,
        }
    }

    /// Notes ability `abil` with its proved yield (`None`: it proves none).
    pub(super) fn note(&mut self, abil: u8, y: Option<LinearYield>) {
        let Some(ly) = y else {
            self.all = false;
            return;
        };
        if self.n >= MAX_ALTS {
            self.all = false;
            return;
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
        };
        self.n += 1;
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
    combos: u32,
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
            combos: 1,
            over: false,
        }
    }
}

impl Multi {
    /// Whether no source of the window has alternatives to try.
    pub(super) const fn is_empty(&self) -> bool {
        self.n == 0
    }

    pub(super) fn contains(&self, idx: usize) -> bool {
        self.at[..self.n].contains(&idx)
    }

    pub(super) fn push_alt(&mut self, idx: usize, base: PlanCand, alt: PlanCand) {
        if let Some(m) = self.at[..self.n].iter().position(|&a| a == idx) {
            let old = self.na[m];
            let next = (self.combos / old as u32).saturating_mul((old + 1) as u32);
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
        }
    }
}

/// How good a chosen set is: the canonical rank, lower is better.
struct Rank {
    creatures: usize,
    n: usize,
    refs: [u32; MAX_CANDS],
}

impl Rank {
    fn of(cands: &[PlanCand], chosen: &[bool]) -> Self {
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

    fn better_than(&self, o: &Self) -> bool {
        (self.creatures, self.n, &self.refs[..self.n]) < (o.creatures, o.n, &o.refs[..o.n])
    }
}

/// The canonical paying subset of `cands` over every combination of `multi`'s
/// abilities: leaves the winning combination's candidates in `cands` and its
/// set in `chosen`, and returns the set's size, as [`plan::best`] does.
pub(super) fn best_over(
    pool: &[u32; unit::CELLS],
    pips: &[u8; 8],
    cands: &mut [PlanCand],
    chosen: &mut [bool],
    multi: &Multi,
    admit: u128,
) -> Option<usize> {
    if multi.n == 0 {
        return plan::best_admit(pool, pips, cands, admit, chosen);
    }
    // The multi sources by ascending ref: the first is the slowest digit.
    let mut order = [0usize; MAX_MULTI];
    for (i, o) in order.iter_mut().enumerate() {
        *o = i;
    }
    order[..multi.n].sort_unstable_by_key(|&i| cands[multi.at[i]].key);
    let mut best: Option<(Rank, usize, [PlanCand; MAX_CANDS], [bool; MAX_CANDS])> = None;
    let mut work = [false; MAX_CANDS];
    for combo in 0..multi.combos {
        let mut rem = combo as usize;
        for &i in order[..multi.n].iter().rev() {
            let na = multi.na[i];
            cands[multi.at[i]] = multi.cand[i][rem % na];
            rem /= na;
        }
        work[..cands.len()].fill(false);
        let Some(k) = plan::best_admit(pool, pips, cands, admit, &mut work[..cands.len()]) else {
            continue;
        };
        let rank = Rank::of(cands, &work);
        if best.as_ref().is_none_or(|b| rank.better_than(&b.0)) {
            let mut cs = [PlanCand::EMPTY; MAX_CANDS];
            cs[..cands.len()].copy_from_slice(cands);
            best = Some((rank, k, cs, work));
        }
    }
    let (_, k, cs, set) = best?;
    cands.copy_from_slice(&cs[..cands.len()]);
    chosen.copy_from_slice(&set[..cands.len()]);
    Some(k)
}

/// Builds a fixed-yield `PlanCand` from a mechanical ability's constant ops.
pub(super) fn fixed_cand_of(
    key: u32,
    creature: bool,
    ab: &Ability<'_>,
    abil: u8,
) -> Option<PlanCand> {
    let mut words = [0u32; 16];
    let mut n = 0usize;
    for &op in ab.effect.ops {
        if let Some(w) = super::yield_of(op, ab.effect.consts) {
            *words.get_mut(n)? = w;
            n += 1;
        }
    }
    PlanCand::fixed(key, creature, &words[..n], abil)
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
        if y.n > 1 {
            if multi.n >= MAX_MULTI || multi.combos.saturating_mul(y.n as u32) > MAX_COMBOS {
                multi.over = true;
            } else {
                multi.at[multi.n] = *n;
                multi.na[multi.n] = y.n;
                multi.cand[multi.n] = cands;
                multi.n += 1;
                multi.combos *= y.n as u32;
            }
        }
        *n += 1;
        Some(())
    }
}
