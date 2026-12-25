//! Canonical planning for mana-costed (coupled) mana abilities (D-XPAR1;
//! CR 605.1a, 601.2g, 605.3a; `canon.rs` grain rule 2). Zero heap allocations.

use gx_core::control::activate::{MAX_ABILITIES, coupled_ready};
use gx_core::control::cast::autopay::plan::{self, Cand as PlanCand, MAX_CANDS, MAX_PLANS, Yield};
use gx_core::control::{Ctx, Decision, Env, admit};
use gx_core::mana::{
    self,
    coupled::{COST_ADMIT, REPEAT},
    typed,
};
use gx_prog::spell::{Ability, GENERIC};
use gx_state::event::{EmitStore, mana as unit};
use gx_state::journal::NoJournal;
use gx_state::zone::{self, status};
use gx_view::{ce::part::Program, chars, derive::Buffer};

use super::CanonSession;
use super::life::{LifeBudget, leaves_self};
use super::multi::{Multi, best_over};
use super::yield_::LinearYield;
use crate::{canon_adapter::St, canon_state::CountingRng};

const MAX_C: usize = 24;
/// Most sources that cost mana one payment activates.
const MAX_DEEP: usize = 4;
/// Most ways to spend mana on one source's own cost the search tries.
const MAX_WAYS: usize = 12;
const C_TY: u8 = 5;
const F_CR: u8 = 1;
const F_TAP: u8 = 2;
const F_SAC: u8 = 4;

type Steps = ([(u16, u8); MAX_CANDS], usize);
type Pool = [u32; unit::CELLS];
type Rank = (usize, usize, [u16; MAX_CANDS]);
type CtxInfo<'a> = (&'a Decision, &'a [u32], &'a [u8; 8], u128, bool);

/// `(obj_ref, flags, cap, abil, cost, yield, what may pay the cost)`.
#[derive(Clone, Copy)]
struct Costed(u16, u8, u8, u8, [u8; 8], LinearYield, u128);

/// `(pool, used_plain_mask, caps_left, steps, creatures, depth)`.
#[derive(Clone, Copy)]
struct St0(Pool, u32, [u8; MAX_C], Steps, usize, usize);

/// `(ctx, plain, costeds, budget, best, most sources that cost mana)`.
struct Search<'a>(
    CtxInfo<'a>,
    &'a [PlanCand],
    &'a [Costed],
    u32,
    Option<(Rank, Steps)>,
    usize,
);

fn push_step(s: &mut Steps, r: u16, ab: u8) -> bool {
    let ok = s.1 < MAX_CANDS;
    if ok {
        (s.0[s.1], s.1) = ((r, ab), s.1 + 1);
    }
    ok
}

/// How many sources `steps` activates: one activated again counts once.
fn sources(steps: &Steps) -> usize {
    let all = &steps.0[..steps.1];
    let new = |&(i, &(r, _)): &(usize, &(u16, u8))| all[..i].iter().all(|s| s.0 != r);
    all.iter().enumerate().filter(new).count()
}

/// Whether `p` makes mana that the payment itself admits, and not only mana for
/// the cost of a source (CR 106.6).
fn pays_total(p: &PlanCand, admit: u128) -> bool {
    match p.yield_ {
        Yield::Fixed { words, len, .. } => words[..usize::from(len)]
            .iter()
            .any(|&w| mana::admits(admit, unit::key_of(w))),
        Yield::Flex { rest, .. } => mana::admits(admit, rest),
    }
}

/// The pool `cost` leaves when it takes `take` units from each cell.
fn less(pool: &Pool, take: &[u16; unit::CELLS]) -> Pool {
    let mut out = *pool;
    for (c, &t) in out.iter_mut().zip(take) {
        if t > 0 {
            let n = unit::count(*c).saturating_sub(t);
            *c = u32::from(n > 0) * (u32::from(unit::key_of(*c)) | (u32::from(n) << 16));
        }
    }
    out
}

/// The pool `pool` leaves once the cost `own` of an ability is paid from it, with mana `admit`
/// admits, as the engine's plan takes it first; the pool itself when `own` is free or not payable.
pub(super) fn after_cost(pool: &Pool, own: &[u8; 8], admit: u128) -> Pool {
    mana::plan(pool, own, admit).map_or(*pool, |take| less(pool, &take))
}

/// The pools `cost` can leave, at most [`MAX_WAYS`]: what the engine's plan
/// takes first, then, for one or two generic units over unrestricted mana, each
/// other kind they could be (the engine spends what the total needs least; CR
/// 601.2g, 605.3a).
fn spend(pool: &Pool, cost: &[u8; 8], admit: u128) -> ([Pool; MAX_WAYS], usize) {
    let (mut out, mut n) = ([[0; unit::CELLS]; MAX_WAYS], 0);
    let Some(take) = mana::plan(pool, cost, admit) else {
        return (out, 0);
    };
    (out[0], n) = (less(pool, &take), n + 1);
    let mut colours = *cost;
    colours[GENERIC] = 0;
    let plain = |&c: &u32| unit::count(c) == 0 || unit::class(unit::key_of(c)) == 0;
    if !(1..=2).contains(&cost[GENERIC]) || !pool.iter().all(plain) {
        return (out, n);
    }
    let Some(fixed) = mana::plan(pool, &colours, admit) else {
        return (out, n);
    };
    let mut add = |take: &[u16; unit::CELLS]| {
        let fits = pool.iter().zip(take).all(|(&c, &t)| unit::count(c) >= t);
        let left = less(pool, take);
        if n < MAX_WAYS && fits && !out[..n].contains(&left) {
            (out[n], n) = (left, n + 1);
        }
    };
    for i in 0..unit::CELLS {
        let mut one = fixed;
        one[i] += 1;
        if cost[GENERIC] == 1 {
            add(&one);
            continue;
        }
        for j in i..unit::CELLS {
            let mut two = one;
            two[j] += 1;
            add(&two);
        }
    }
    (out, n)
}

impl Search<'_> {
    fn payer(&self, st: &mut St0, pi: usize, p: PlanCand, ty: u8) -> bool {
        let (Some(ab), Ok(r)) = (p.ability_for(ty), u16::try_from(p.key)) else {
            return false;
        };
        match p.yield_ {
            Yield::Fixed { words, len, .. } => {
                words[..usize::from(len)]
                    .iter()
                    .for_each(|&w| mana::merge(&mut st.0, w));
            }
            Yield::Flex { rest, .. } if usize::from(ty) < unit::TYPES => {
                mana::merge(
                    &mut st.0,
                    unit::word((rest & 0xf0ff) | (u16::from(ty) << 8), 1),
                );
            }
            Yield::Flex { .. } => return false,
        }
        if !push_step(&mut st.3, r, ab) {
            return false;
        }
        let seen = st.3.0[..st.3.1 - 1].iter().any(|s| s.0 == r);
        st.1 |= 1u32 << pi;
        st.4 += usize::from(p.creature && !seen);
        for (cj, o) in self.2.iter().enumerate() {
            if o.0 == r && (o.1 & F_TAP != 0 || self.0.4) {
                st.2[cj] = 0;
            }
        }
        true
    }

    /// Activates `c` from each pool its cost can leave of `st`'s; `false` when
    /// that pool does not pay it.
    fn pay<P: Program>(&mut self, s: &mut CanonSession<'_, P>, st: St0, c: &Costed) -> bool {
        let (ways, n) = spend(&st.0, &c.4, c.6);
        for &after in &ways[..n] {
            self.step(s, st, c, after);
        }
        n > 0
    }

    fn step<P: Program>(&mut self, s: &mut CanonSession<'_, P>, mut st: St0, c: &Costed, p: Pool) {
        let seen = st.3.0[..st.3.1].iter().any(|&(r, _)| r == c.0);
        (st.0, st.4, st.5) = (p, st.4 + usize::from(c.1 & F_CR != 0 && !seen), st.5 + 1);
        c.5.words[..usize::from(c.5.len)]
            .iter()
            .for_each(|&w| mana::merge(&mut st.0, w));
        if push_step(&mut st.3, c.0, c.3) {
            self.run(s, st);
        }
    }

    fn run<P: Program>(&mut self, s: &mut CanonSession<'_, P>, st: St0) {
        if self.3 == 0 {
            return;
        }
        self.3 -= 1;
        let worse = self
            .4
            .is_some_and(|(b, _)| st.4 > b.0 || (st.4 == b.0 && sources(&st.3) >= b.1));
        if worse || (st.5 > 0 && self.finish(s, &st)) || st.5 >= self.5 || st.3.1 >= MAX_CANDS {
            return;
        }
        for (ci, c) in self.2.iter().enumerate() {
            if st.2[ci] == 0 || self.3 == 0 {
                continue;
            }
            let (mut base, tap, sac) = (st, c.1 & F_TAP != 0, c.1 & F_SAC != 0);
            base.2[ci] -= u8::from(base.2[ci] != REPEAT);
            for (cj, o) in self.2.iter().enumerate() {
                if o.0 == c.0
                    && (sac || (tap && o.1 & F_TAP != 0) || (!tap && c.2 == 1 && o.4 == c.4))
                {
                    base.2[cj] = 0;
                }
            }
            if tap || sac {
                for (pi, p) in self.1.iter().enumerate() {
                    base.1 |= u32::from(p.key == u32::from(c.0)) << pi;
                }
            }
            let paid = self.pay(s, base, c);
            if paid {
                self.try_c(s, base, c);
            }
            self.fund_plain(s, base, c, paid);
        }
    }

    /// `mana::plan` spends `{C}` first for generic pips: try one `{C}` source
    /// when the pool lacks `{C}` so a needed coloured unit is preserved.
    fn try_c<P: Program>(&mut self, s: &mut CanonSession<'_, P>, base: St0, c: &Costed) {
        let has_c = base
            .0
            .iter()
            .any(|&w| unit::count(w) > 0 && unit::ty(unit::key_of(w)) == C_TY);
        if c.4[GENERIC] == 0 || has_c {
            return;
        }
        for cr in [false, true] {
            let hit = self.1.iter().enumerate().find(|&(pi, p)| {
                base.1 & (1u32 << pi) == 0
                    && p.creature == cr
                    && match p.yield_ {
                        Yield::Fixed { words, len, .. } => words[..usize::from(len)]
                            .iter()
                            .any(|&w| unit::ty(unit::key_of(w)) == C_TY),
                        Yield::Flex { mask, .. } => mask & (1u8 << C_TY) != 0,
                    }
            });
            let mut ns = base;
            if let Some((pi, &p)) = hit
                && self.payer(&mut ns, pi, p, C_TY)
            {
                self.pay(s, ns, c);
            }
        }
    }

    /// Funds `c`'s cost from plain sources. With `kept` the pool already pays it, and
    /// the sources pay it too, so the pool's mana stays for the total: a unit made by
    /// another source's cost is not spent on this one (CR 601.2g, 605.3a).
    fn fund_plain<P: Program>(
        &mut self,
        s: &mut CanonSession<'_, P>,
        base: St0,
        c: &Costed,
        kept: bool,
    ) {
        let own = if kept { [0; unit::CELLS] } else { base.0 };
        let (mut dd, mut map, mut nd) = ([PlanCand::EMPTY; MAX_CANDS], [0usize; MAX_CANDS], 0);
        let lim = c.4.iter().map(|&p| usize::from(p)).sum::<usize>().max(1);
        for (pi, &p) in self.1.iter().enumerate() {
            let eq = |x: &&PlanCand| x.creature == p.creature && x.yield_ == p.yield_;
            if base.1 & (1u32 << pi) == 0 && dd[..nd].iter().filter(eq).count() < lim {
                (dd[nd], map[nd], nd) = (p, pi, nd + 1);
            }
        }
        let (mut masks, ds) = ([0u32; MAX_PLANS], &dd[..nd]);
        let Some(nm) = plan::each_minimal(&own, &c.4, ds, c.6, &mut masks) else {
            return;
        };
        for &mask in &masks[..nm] {
            if self.3 == 0 {
                break;
            }
            let (mut ch, mut asg, mut ns) = ([false; MAX_CANDS], [unit::NO_TYPE; MAX_CANDS], base);
            for (j, slot) in ch.iter_mut().enumerate().take(nd) {
                *slot = mask & (1u32 << j) != 0;
            }
            if !plan::assign_admit(&own, &c.4, ds, &ch[..nd], c.6, &mut asg[..nd]) {
                continue;
            }
            s.least_life(self.0.1, (&own, &c.4, c.6), (ds, &ch[..nd]), &mut asg[..nd]);
            let ok = (0..nd)
                .filter(|&j| ch[j])
                .all(|j| self.payer(&mut ns, map[j], ds[j], asg[j]));
            if ok {
                self.pay(s, ns, c);
            }
        }
    }

    fn finish<P: Program>(&mut self, s: &mut CanonSession<'_, P>, st: &St0) -> bool {
        let (mut rem, mut rn) = ([PlanCand::EMPTY; MAX_CANDS], 0);
        let ((d, codes, pips, admit, _), mut rm) = (self.0, Multi::new());
        for (i, &p) in self.1.iter().enumerate() {
            if st.1 & (1u32 << i) == 0 && pays_total(&p, admit) {
                (rem[rn], rn) = (p, rn + 1);
            }
        }
        // A creature whose mana ability taps nothing may still be tapped for convoke (CR 702.51a, 602.2b).
        let untapped = |&(r, ab): &(u16, u8)| {
            let costed = self.2.iter().find(|c| (c.0, c.3) == (r, ab));
            costed.is_some_and(|c| c.1 & (F_TAP | F_SAC) == 0)
        };
        let (mut gone, mut ng) = ([(0u16, 0u8); MAX_CANDS], 0);
        for &step in st.3.0[..st.3.1].iter().filter(|s| !untapped(s)) {
            (gone[ng], ng) = (step, ng + 1);
        }
        rn = s.add_altpay((d, codes, pips), (&mut rem, &mut rm), rn, &gone[..ng]);
        let (mut ch, mut asg) = ([false; MAX_CANDS], [unit::NO_TYPE; MAX_CANDS]);
        let (rs, cs, ag) = (&mut rem[..rn], &mut ch[..rn], &mut asg[..rn]);
        if rm.over
            || best_over(&st.0, pips, rs, cs, &rm, admit).is_none()
            || !plan::assign_admit(&st.0, pips, rs, cs, admit, ag)
        {
            return false;
        }
        s.least_life(codes, (&st.0, pips, admit), (rs, cs), ag);
        let (mut tail, mut nt, mut cr) = ([(0u16, u8::MAX); MAX_CANDS], 0, st.4);
        for i in (0..rn).filter(|&i| cs[i]) {
            let (Some(ab), Ok(r)) = (rs[i].ability_for(ag[i]), u16::try_from(rs[i].key)) else {
                return false;
            };
            let seen = st.3.0[..st.3.1].iter().chain(&tail[..nt]).any(|s| s.0 == r);
            cr += usize::from(rs[i].creature && !seen);
            (tail[nt], nt) = ((r, ab), nt + 1);
        }
        tail[..nt].sort_unstable_by_key(|&(r, _)| r);
        let mut full = st.3;
        if !tail[..nt]
            .iter()
            .all(|&(r, ab)| push_step(&mut full, r, ab))
        {
            return false;
        }
        let mut refs = [0u16; MAX_CANDS];
        for (dst, &(r, _)) in refs.iter_mut().zip(&full.0[..full.1]) {
            *dst = r;
        }
        refs[..full.1].sort_unstable();
        let mut n = 0;
        for i in 0..full.1 {
            if n == 0 || refs[n - 1] != refs[i] {
                (refs[n], n) = (refs[i], n + 1);
            }
        }
        refs[n..].fill(0);
        let rk = (cr, n, refs);
        if self
            .4
            .is_none_or(|(b, _)| (rk.0, rk.1, &rk.2[..rk.1]) < (b.0, b.1, &b.2[..b.1]))
        {
            self.4 = Some((rk, full));
        }
        true
    }
}

impl<P: Program> CanonSession<'_, P> {
    /// Permanent `at` of the battlefield, where `seat` controls it and it may have abilities; `None` past the last.
    fn source_at(&mut self, seat: u8, at: usize) -> Option<Option<u16>> {
        let (v, r) = (self.d.view(), EmitStore::regions(self.g));
        let &si = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n)).get(at)?;
        let i = usize::from(si);
        let live = r.slots.get(i)?.status & status::PHASED_OUT == 0;
        let mine = chars::get(&v, i).is_some_and(|e| {
            e.controller() == seat && (e.flags & chars::ch_flag::LOST_ALL == 0 || e.granted != 0)
        });
        Some((mine && live).then_some(si))
    }

    /// The mana that may pay the cost of a mana ability of the permanent in `slot`: what any ability's
    /// cost admits ([`COST_ADMIT`]), and what may be spent on abilities of a source like it (CR 106.6).
    pub(super) fn cost_admit(&mut self, slot: u16) -> u128 {
        if !self.book.has_restricted_mana() {
            return COST_ADMIT;
        }
        let entry = chars::get(&self.d.view(), usize::from(slot));
        let own = entry.and_then(|e| admit::ability_mask(self.book, &e, true).ok());
        COST_ADMIT | own.unwrap_or(0)
    }

    /// What the sources of a payment of `seat` may make: what the payment admits, and with `costed` also mana
    /// that pays only the cost of a source that costs mana ([`Self::cost_admit`]). Caller must have pulled `chars`.
    pub(super) fn widest(&mut self, seat: u8, admit: u128, costed: bool) -> u128 {
        if !costed {
            return admit;
        }
        let mut all = admit | COST_ADMIT;
        if !self.book.has_restricted_mana() {
            return all;
        }
        for at in 0.. {
            let Some(si) = self.source_at(seat, at) else {
                break;
            };
            let Some(si) = si else { continue };
            let costs = |ab: Ability<'_>| ab.mana && ab.cost != [0; 8];
            if (0..MAX_ABILITIES).any(|i| self.slot_ability(si, i).is_some_and(costs)) {
                let own = self.cost_admit(si);
                // A mask names the creature types of one payment only: those of the first stay (CR 106.6, 205.3m).
                let typed = self.book.chosen_type_mana() && all >> typed::SPELL & 0b11 != 0;
                all |= if typed {
                    own & ((1 << typed::FIRST) - 1)
                } else {
                    own
                };
            }
        }
        all
    }

    fn collect_costed(
        &mut self,
        (seat, sac, admit, pips): (u8, bool, u128, &[u8; 8]),
        out: &mut [Costed; MAX_C],
    ) -> usize {
        let (mut want, mut nc) = (
            (0..unit::TYPES).fold(0u8, |m, t| m | (u8::from(pips[t] > 0) << t)),
            0,
        );
        for at in 0.. {
            let Some(si) = self.source_at(seat, at) else {
                break;
            };
            let Some((si, rf)) = si.and_then(|si| Some((si, self.refs.ref_of(self.g, si)?))) else {
                continue;
            };
            let cr = self.slot_is_creature(si);
            for i in 0..MAX_ABILITIES {
                let Some(ab) = self.slot_ability(si, i) else {
                    continue;
                };
                let sac_s = ab.costs.iter().any(|l| leaves_self(l.kind));
                if !ab.mana || ab.cost == [0; 8] || (sac_s && !sac) {
                    continue;
                }
                let (mut env, mut log) = (Env::new(&mut self.rng, self.book, &mut *self.x), ());
                let cap = coupled_ready(
                    &mut Ctx::<NoJournal, (), St, CountingRng>::new(
                        self.g, self.d, &mut log, &mut env,
                    ),
                    seat,
                    si,
                    &ab,
                );
                if cap == 0 {
                    continue;
                }
                let (before, own) = (nc, self.cost_admit(si));
                let fl =
                    (u8::from(cr) * F_CR) | (u8::from(ab.tap) * F_TAP) | (u8::from(sac_s) * F_SAC);
                let mut note = |y| {
                    if nc < MAX_C {
                        (out[nc], nc) = (Costed(rf, fl, cap, i, ab.cost, y, own), nc + 1);
                    }
                };
                // Units of a type each picked on its own: one entry for each way worth it.
                if let Some(e) = self.each_unit(si, &ab, admit) {
                    super::each::ways(e, pips, note);
                } else if let Some(y) = self.linear_yield(seat, si, &ab, admit) {
                    note(y);
                }
                for t in (0..unit::TYPES).filter(|_| nc > before) {
                    want |= u8::from(ab.cost[t] > 0) << t;
                }
            }
        }
        out[..nc].sort_unstable_by_key(|c| (c.0, c.3));
        let (mut k, mut prev, mut kept) = (0, u16::MAX, false);
        for i in 0..nc {
            let c = out[i];
            if c.0 != prev {
                (prev, kept) = (c.0, false);
            }
            let drop_g =
                c.5.single_unit()
                    .is_some_and(|u| want & (1u8 << unit::ty(u)) == 0);
            if drop_g && kept {
                continue;
            }
            (kept, out[k], k) = (kept | drop_g, c, k + 1);
        }
        k
    }

    pub(super) fn try_plan_costed(
        &mut self,
        (d, codes, pips, pool, admit, sac): (&Decision, &[u32], &[u8; 8], &Pool, u128, bool),
        (base, multi): (&[PlanCand], &Multi),
        (life, budgeted): (&LifeBudget, bool),
    ) -> Option<Result<(), &'static str>> {
        let mut cs = [Costed(0, 0, 0, 0, [0; 8], LinearYield::EMPTY, 0); MAX_C];
        let nc = self.collect_costed((d.seat, sac, admit, pips), &mut cs);
        if nc == 0 {
            return None;
        }
        let mut caps = [0u8; MAX_C];
        for i in 0..nc {
            caps[i] = cs[i].2;
        }
        let mut best = None;
        // Where the search runs out of tries on a long board, it starts again with the payments of few such sources.
        for deepest in [MAX_DEEP].into_iter().chain(1..=MAX_DEEP) {
            let mut budget = 256u32;
            for combo in 0..multi.combo_count().clamp(1, 16) {
                let mut plain = [PlanCand::EMPTY; MAX_CANDS];
                plain[..base.len()].copy_from_slice(base);
                multi.instantiate(combo, &mut plain[..base.len()]);
                plain[..base.len()].sort_unstable_by_key(|c| c.key);
                let ctx = (d, codes, pips, admit, sac);
                let mut s = Search(ctx, &plain[..base.len()], &cs[..nc], budget, best, deepest);
                let empty = ([(0, u8::MAX); MAX_CANDS], 0);
                s.run(self, St0(*pool, 0, caps, empty, 0, 0));
                (budget, best) = (s.3, s.4);
                if budget == 0 {
                    break;
                }
            }
            // A search that ended by itself has seen every payment.
            if budget > 0 && deepest == MAX_DEEP {
                break;
            }
        }
        let (_, (pairs, len)) = best.filter(|(_, (_, l))| *l > 0 && *l <= MAX_CANDS)?;
        (self.mana_plan.frame, self.mana_plan.fallback) = (d.frame, false);
        (self.mana_plan.len, self.mana_plan.used) = (len as u8, 0);
        for (i, &(r, ab)) in pairs[..len].iter().enumerate() {
            (self.mana_plan.refs[i], self.mana_plan.abils[i]) = (r, ab);
        }
        if life.saw_life && self.plan_life_cost(codes) > life.limit {
            self.mana_plan.clear();
            return Some(Err(if budgeted { "best" } else { "life" }));
        }
        Some(Ok(()))
    }
}

#[cfg(test)]
#[path = "canon_mana_own_cost_tests.rs"]
mod own_cost_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn pool_of(words: &[u32]) -> Pool {
        let mut p = [0; unit::CELLS];
        words.iter().for_each(|&w| mana::merge(&mut p, w));
        p
    }

    #[test]
    fn the_pool_a_source_leaves_is_what_its_own_cost_does_not_take() {
        let w = unit::word(unit::key(0, 0, unit::GENERIC), 4);
        let u = unit::word(unit::key(0, 1, unit::GENERIC), 1);
        let mut cost = [0u8; 8];
        cost[GENERIC] = 5;
        let left = after_cost(&pool_of(&[w, u]), &cost, COST_ADMIT);
        assert!(left.iter().all(|&c| unit::count(c) == 0), "{left:?}");
        cost[GENERIC] = 6;
        let kept = pool_of(&[w, u]);
        assert_eq!(
            after_cost(&kept, &cost, COST_ADMIT),
            kept,
            "an unpayable cost takes nothing"
        );
    }
}
