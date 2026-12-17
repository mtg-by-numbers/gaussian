//! The net prior at a node the tree creates (N2, `[seat.eval] prior =
//! "net"`): read where the world that creates the node stands, over that
//! world's candidates, before the leaf is settled; and, when the searching
//! seat decides there and the leaf is read where it stands, from the same
//! net `eval` as the leaf's value. Kept in a child module of `select` so
//! that file stays under the line cap.
//!
//! Design: [`crate::tree::node`] ("A net prior"), [`crate::eval::net`].

use gx_core::control::Decision;
use gx_infer::fixed::softmax_q16;
use gx_infer::model::LOGIT_SHIFT;

use gx_view::ce::part::Program;

use crate::eval::{Ask, Evaluator, NETS};
use crate::sim::walk::{self, At};
use crate::sim::world::World;
use crate::sim::{CandOrder, Config, Leaf, MAX_CANDIDATES, SEATS, Settle};
use crate::tree::key::Cands;
use crate::tree::node::{ONE, Priors};
use crate::tree::pay::{self, Ask as Point, Buf, Plans};
use crate::tree::rank::Ranker;
use crate::tree::scored::{Heads, Held, wider};

/// Domain tag for deterministic root Dirichlet(1) prior exploration noise.
const ROOT_NOISE_TAG: u64 = u64::from_be_bytes(*b"rootnois");
/// Domain tag of the same noise at any other concentration.
const ROOT_GAMMA_TAG: u64 = u64::from_be_bytes(*b"rootgamm");

use super::Outcome;
use super::Sim;
use super::{Policy, Searcher};

impl<'a, P: Policy + Clone> Searcher<'a, P> {
    /// Sets one-shot external Q16 policy logits (one per legal code index of
    /// the next root) used to seed the root's PUCT prior (and rank root
    /// candidates when `cand_order == CandOrder::Net`) on the next [`Self::run`].
    /// Cleared automatically when `run` consumes or skips the root; non-root
    /// tree nodes keep using [`Self::with_eval`].
    pub fn set_root_prior(&mut self, logits: &[i32]) {
        self.root_logits.clear();
        self.root_logits.extend_from_slice(logits);
    }

    /// Clears any pending one-shot external root prior logits.
    pub fn clear_root_prior(&mut self) {
        self.root_logits.clear();
    }

    /// Clears any one-shot root prior on an unsearched early return from `run`.
    pub(super) fn skip_run(&mut self, out: Outcome) -> Outcome {
        self.root_logits.clear();
        out
    }

    /// Clears any one-shot root prior on an unsearched early return from `root_point`.
    pub(super) fn drop_root_prior<T>(&mut self) -> Option<T> {
        self.root_logits.clear();
        None
    }

    /// What the tree's selection reads of `cfg` in a search for `seat`: the
    /// exploration constant, the first-play reduction, whether edges hold
    /// priors, and the paranoid seat.
    pub(super) fn set_selection(&mut self, cfg: &Config, seat: u8) {
        self.tree.set_cpuct(cfg.cpuct);
        self.tree.set_fpu(cfg.fpu);
        self.tree.set_priors(self.uses_priors(cfg));
        self.tree.set_paranoid((!cfg.max_n).then_some(seat));
    }

    /// Whether this run seeds edge priors (net, root noise, base prior, or
    /// one-shot external root logits).
    pub(super) fn uses_priors(&self, cfg: &Config) -> bool {
        self.eval.prior_on()
            || cfg.noise > 0
            || self.eval.prior_base() > 0
            || self.eval.prior_base_opp() > 0
            || !self.root_logits.is_empty()
    }

    /// The root's candidates and plans at `ask`, ordered by external root
    /// logits (when supplied) or the net's policy score when `cfg.cand_order`
    /// is `net` and the list is wider than the cap.
    pub(super) fn root_planned(&mut self, ask: &Point<'_>, cfg: &Config) -> (Cands, Plans) {
        if self.root_logits.len() >= ask.codes.len() {
            let ext = (cfg.cand_order == CandOrder::Net
                && ask.codes.len() > ask.cap
                && wider(&self.world.g, ask))
            .then(|| Ranker::scored(&self.root_logits));
            let World { g, d, x, .. } = &mut self.world;
            let mut buf = Buf { g, d, x };
            return pay::planned(&mut buf, self.program, ask, cfg, ext.as_ref());
        }
        let read = net_read(
            &mut self.eval,
            &mut self.world,
            self.program,
            ask,
            cfg,
            false,
        );
        let net = read.map(|(l, _)| Ranker::scored(l));
        let World { g, d, x, .. } = &mut self.world;
        let mut buf = Buf { g, d, x };
        let (mut c, p) = pay::planned(&mut buf, self.program, ask, cfg, net.as_ref());
        if let Some((l, h)) = read {
            c.held = Held::of(c.as_slice(), l, h);
        }
        (c, p)
    }

    /// The root prior over `cands`: external Q16 logits when supplied via
    /// [`Self::set_root_prior`], else [`Self::prior_here`]. Consumes and clears
    /// any pending one-shot root logits.
    pub(super) fn root_prior(
        &mut self,
        dec: &Decision,
        codes: &[u32],
        cands: &Cands,
        out: &mut Outcome,
    ) -> Option<Priors> {
        let p = if self.root_logits.len() >= codes.len() {
            logits_priors(cands, &self.root_logits)
        } else {
            self.prior_here(dec, codes, cands, out)
        };
        self.root_logits.clear();
        p
    }

    /// The net prior over `cands` at `dec` (legal list `codes`) where the
    /// world stands, when the evaluator reads one; a refusal is counted and
    /// the node keeps the uniform prior.
    pub(super) fn prior_here(
        &mut self,
        dec: &Decision,
        codes: &[u32],
        cands: &Cands,
        out: &mut Outcome,
    ) -> Option<Priors> {
        if !self.eval.prior_on() {
            return base_priors(cands, self.eval.prior_base());
        }
        let (mut p, code) = priors_of(cands);
        let n = usize::from(p.n);
        if let Some(l) = held_scores(cands) {
            let r = self.eval.prior_scored(&code[..n], &l[..n], &mut p.p[..n]);
            out.prior_held += 1;
            return self.kept(r.is_ok(), p, out);
        }
        let w = &mut self.world;
        let ask = Ask {
            dec,
            codes,
            cands: &code[..n],
            out: &mut p.p[..n],
        };
        let r = self
            .eval
            .prior(&mut w.g, &mut w.d, self.program, &mut w.x, ask);
        self.kept(r.is_ok(), p, out)
    }

    /// The leaf where the world stands at `at` (as `leaf_at` reads it) and,
    /// at a searched point with a net prior, the prior there, read before
    /// the leaf moves the world. One net `eval` answers both when the
    /// searching seat decides at `at`, the leaf is `mix` reading a net slot,
    /// no oracle scores it, and the settle would not move the world (none, or
    /// `stack` with the stack empty): the leaf is then the bits `leaf_at`
    /// gives.
    pub(super) fn leaf_prior(
        &mut self,
        at: At,
        (codes, cands): (&[u32], &Cands),
        sim: &mut Sim,
        out: &mut Outcome,
    ) -> ([i64; SEATS], Option<Priors>) {
        let At::Searched(dec) = at else {
            return (self.leaf_at(at, sim, out), None);
        };
        if !self.eval.prior_on() {
            let b = if dec.answerer == sim.searching {
                self.eval.prior_base()
            } else {
                self.eval.prior_base_opp()
            };
            let p = base_priors(cands, b);
            return (self.leaf_at(at, sim, out), p);
        }
        let still = match sim.cfg.leaf_settle {
            Settle::None => true,
            Settle::Stack => walk::stack_empty(&self.world),
            Settle::Turn | Settle::Turns(_) => false,
        };
        let shared = still
            && sim.cfg.leaf == Leaf::Mix
            && self.eval.reads_net()
            && self.oracle.is_none()
            && dec.answerer == sim.searching;
        if !shared {
            let p = self.prior_here(&dec, codes, cands, out);
            return (self.leaf_at(at, sim, out), p);
        }
        if !walk::stack_empty(&self.world) {
            out.leaf_stack += 1;
        }
        let (mut p, code) = priors_of(cands);
        let n = usize::from(p.n);
        let w = &mut self.world;
        if let (Some(l), Some(h)) = (held_scores(cands), cands.held.and_then(|h| h.heads)) {
            let v = self.eval.value_held(
                (&mut w.g, &mut w.d, &mut w.x),
                self.program,
                sim.searching,
                &h,
            );
            let r = self.eval.prior_scored(&code[..n], &l[..n], &mut p.p[..n]);
            out.prior_shared += 1;
            out.prior_held += 1;
            return (v, self.kept(r.is_ok(), p, out));
        }
        let ask = Ask {
            dec: &dec,
            codes,
            cands: &code[..n],
            out: &mut p.p[..n],
        };
        let (v, r) = self.eval.value_prior(
            &mut w.g,
            &mut w.d,
            self.program,
            &mut w.x,
            sim.searching,
            ask,
        );
        out.prior_shared += 1;
        (v, self.kept(r.is_ok(), p, out))
    }

    /// Seeds node `c`'s pending priors, when it has them.
    pub(super) fn seed(&mut self, c: u32, p: Option<&Priors>, out: &mut Outcome) {
        if let Some(p) = p {
            self.tree.seed(c, p);
            out.priors += 1;
        }
    }

    /// `p` when the prior was read, else counts the refusal.
    fn kept(&self, ok: bool, p: Priors, out: &mut Outcome) -> Option<Priors> {
        if ok {
            return Some(p);
        }
        out.prior_refused += 1;
        None
    }
}

/// The net's policy logits over the list of `ask` at its decision, read in
/// the world `w` stands at, when `cfg.cand_order` is [`CandOrder::Net`], the
/// evaluator reads a prior and the list holds more distinct moves than the
/// cap ([`wider`]: a list that fits keeps the key order and costs no read);
/// `None` leaves the key order. This is the point's only net `eval`: the
/// prior's shares come from these logits ([`held_scores`]) and, with `heads`,
/// the leaf's value heads too.
pub(super) fn net_read<'e>(
    eval: &'e mut Evaluator,
    w: &mut World,
    program: &dyn Program,
    ask: &Point<'_>,
    cfg: &Config,
    heads: bool,
) -> Option<(&'e [i32], Option<Heads>)> {
    if cfg.cand_order != CandOrder::Net
        || ask.codes.len() <= ask.cap
        || !eval.prior_on()
        || !wider(&w.g, ask)
    {
        return None;
    }
    let mut h = [[0; SEATS]; NETS];
    let l = eval
        .logits(
            (&mut w.g, &mut w.d, &mut w.x),
            program,
            ask.dec,
            ask.codes,
            heads.then_some(&mut h),
        )
        .ok()?;
    Some((l, heads.then_some(h)))
}

/// The held logit of each candidate of `cands`, when one net read scored them
/// all.
fn held_scores(cands: &Cands) -> Option<[i32; MAX_CANDIDATES]> {
    cands.held?.scores(cands.as_slice())
}

/// Converts external Q16 policy logits (one per legal code index) into Q16
/// [`Priors`] over `cands`, deduplicating distinct codes through
/// [`softmax_q16`] and splitting any shared code's share evenly across its
/// variants (matching [`crate::eval::net::Read::shares_of`]).
pub(super) fn logits_priors(cands: &Cands, logits: &[i32]) -> Option<Priors> {
    let n = usize::from(cands.n).min(MAX_CANDIDATES);
    if n < 2 {
        return None;
    }
    let (mut p, codes) = priors_of(cands);
    let mut uniq = [0u16; MAX_CANDIDATES];
    let mut score = [0i32; MAX_CANDIDATES];
    let mut m = 0usize;
    for &c in &codes[..n] {
        if !uniq[..m].contains(&c) {
            uniq[m] = c;
            score[m] = logits.get(usize::from(c)).copied().unwrap_or(0);
            m += 1;
        }
    }
    let mut share = [0i32; MAX_CANDIDATES];
    softmax_q16(&score[..m], LOGIT_SHIFT, &mut share[..m]).ok()?;
    for (dst, &c) in p.p[..n].iter_mut().zip(&codes[..n]) {
        let j = uniq[..m].iter().position(|&x| x == c).unwrap_or(0);
        let k = codes[..n].iter().filter(|&&x| x == c).count().max(1) as i32;
        *dst = (share[j] / k).max(1) as u32;
    }
    Some(p)
}

/// The base answer (candidate 0) at `base` of 65,536, the rest evenly (each
/// at least 1, so the sum stays at most `ONE`); `None` when off or a single
/// candidate.
pub(super) fn base_priors(cands: &Cands, base: u32) -> Option<Priors> {
    let n = usize::from(cands.n).min(MAX_CANDIDATES);
    if base == 0 || n < 2 {
        return None;
    }
    let (mut p, _) = priors_of(cands);
    let others = n as u32 - 1;
    let p0 = base.min((ONE as u32) - others);
    let rest = ((ONE as u32) - p0) / others;
    for (i, x) in p.p[..n].iter_mut().enumerate() {
        *x = if i == 0 { p0 } else { rest };
    }
    Some(p)
}

/// The keys of `cands` in a [`Priors`] with no prior yet, and each one's
/// code index.
fn priors_of(cands: &Cands) -> (Priors, [u16; MAX_CANDIDATES]) {
    let mut p = Priors {
        n: cands.n,
        ..Priors::default()
    };
    let mut code = [0u16; MAX_CANDIDATES];
    for ((k, c), x) in p.key.iter_mut().zip(&mut code).zip(cands.as_slice()) {
        (*k, *c) = (x.key, x.code);
    }
    (p, code)
}

/// A uniform draw in (0, 1) from 64 random bits.
fn unit(r: u64) -> f64 {
    ((r >> 11) as f64 + 0.5) * (1.0 / (1u64 << 53) as f64)
}

/// A Gamma(`alpha`, 1) draw for candidate `i` from its own seeded stream:
/// the squeeze-free Marsaglia-Tsang rejection at `alpha >= 1`, and below 1
/// the draw at `alpha + 1` times `u^(1 / alpha)`. A try fails under 5% of the
/// time; after 64 failures it is the mean.
fn gamma(alpha: f64, cx_seed: u64, i: usize) -> f64 {
    let mut k = 0u64;
    let mut next = || {
        k += 1;
        unit(gx_policy::seed::mix(
            cx_seed ^ (i as u64) ^ (k << 32),
            ROOT_GAMMA_TAG,
        ))
    };
    let (a, boost) = if alpha < 1.0 {
        (alpha + 1.0, (next().ln() / alpha).exp())
    } else {
        (alpha, 1.0)
    };
    let d = a - 1.0 / 3.0;
    let c = 1.0 / (9.0 * d).sqrt();
    for _ in 0..64 {
        let (u, w) = (next(), next());
        let x = (-2.0 * u.ln()).sqrt() * (core::f64::consts::TAU * w).cos();
        let t = 1.0 + c * x;
        let v = t * t * t;
        if v > 0.0 && next().ln() < 0.5 * x * x + d - d * v + d * v.ln() {
            return d * v * boost;
        }
    }
    a * boost
}

/// Mixes deterministic Dirichlet(`alpha`) exploration noise into the root
/// prior when `noise > 0` and `cands.n > 1`, returning `prior` untouched when
/// `noise == 0`. Both are Q16; `alpha` 1.0 draws normalized Exp(1) values.
pub(super) fn apply_root_noise(
    cands: &Cands,
    prior: Option<Priors>,
    (noise, alpha): (u32, u32),
    cx_seed: u64,
) -> Option<Priors> {
    if noise == 0 || cands.n <= 1 {
        return prior;
    }
    let n = usize::from(cands.n).min(MAX_CANDIDATES);
    let has_base = prior.is_some();
    let mut p = match prior {
        Some(p) => p,
        None => priors_of(cands).0,
    };
    let p_sum: f64 = if has_base {
        p.p[..n].iter().map(|&x| f64::from(x)).sum()
    } else {
        0.0
    };
    let mut exp = [0.0f64; MAX_CANDIDATES];
    let mut sum_e = 0.0f64;
    for (i, slot) in exp[..n].iter_mut().enumerate() {
        let e = if i128::from(alpha) == ONE {
            -unit(gx_policy::seed::mix(cx_seed ^ (i as u64), ROOT_NOISE_TAG)).ln()
        } else {
            gamma(f64::from(alpha) / (ONE as f64), cx_seed, i)
        };
        *slot = e;
        sum_e += e;
    }
    let eps = f64::from(noise) / (ONE as f64);
    let inv_n = 1.0 / (n as f64);
    let mut sum_q = 0u32;
    let mut max_i = 0usize;
    let mut max_q = 0u32;
    for (i, &e) in exp[..n].iter().enumerate() {
        let base = if p_sum > 0.0 {
            f64::from(p.p[i]) / p_sum
        } else {
            inv_n
        };
        let d = if sum_e > 0.0 { e / sum_e } else { inv_n };
        let mixed = (1.0 - eps) * base + eps * d;
        let q = (mixed * (ONE as f64)).round().max(1.0) as u32;
        p.p[i] = q;
        sum_q += q;
        if q > max_q {
            max_q = q;
            max_i = i;
        }
    }
    let target = ONE as u32;
    if sum_q > target {
        p.p[max_i] = p.p[max_i].saturating_sub(sum_q - target).max(1);
    } else if sum_q < target {
        p.p[max_i] = p.p[max_i].saturating_add(target - sum_q);
    }
    Some(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::key::{Cand, EdgeKey};

    fn make_cands(n: u8) -> Cands {
        let mut cands = Cands {
            n,
            ..Cands::default()
        };
        for i in 0..usize::from(n) {
            cands.c[i] = Cand {
                key: EdgeKey(i as u64 + 1),
                code: i as u16,
                variant: None,
            };
        }
        cands
    }

    /// Over many roots of `n` candidates a share of Dirichlet(a) has mean
    /// `1 / n` and variance `(n - 1) / (n^2 (n a + 1))`; noise 1.0 leaves the
    /// share itself.
    #[test]
    fn root_noise_has_its_concentrations_spread() {
        let one = ONE as u32;
        for (alpha, n) in [(0.3, 2u8), (0.3, 6), (1.0, 6), (1.75, 3), (10.0, 6)] {
            let (cands, q) = (make_cands(n), (alpha * ONE as f64) as u32);
            let (roots, k) = (20_000u64, f64::from(n));
            let (mut sum, mut sq) = (0.0f64, 0.0f64);
            for s in 0..roots {
                let seed = gx_policy::seed::splitmix64(s);
                let p = apply_root_noise(&cands, None, (one, q), seed).expect("noise");
                assert_eq!(p.p[..usize::from(n)].iter().sum::<u32>(), one);
                let x = f64::from(p.p[0]) / ONE as f64;
                (sum, sq) = (sum + x, sq + x * x);
            }
            let mean = sum / roots as f64;
            let var = sq / roots as f64 - mean * mean;
            let want = (k - 1.0) / (k * k * (k * alpha + 1.0));
            assert!(
                (mean - 1.0 / k).abs() < 0.01,
                "alpha {alpha} n {n}: mean {mean}"
            );
            assert!(
                (var / want - 1.0).abs() < 0.06,
                "alpha {alpha} n {n}: {var} {want}"
            );
        }
        assert!(apply_root_noise(&make_cands(4), None, (0, one / 2), 7).is_none());
    }

    #[test]
    fn base_priors_shares_bounds_and_single_candidate() {
        let one = ONE as u32;
        assert!(base_priors(&make_cands(0), 45_875).is_none());
        assert!(base_priors(&make_cands(1), 45_875).is_none());
        assert!(base_priors(&make_cands(4), 0).is_none());
        for n in 2..=MAX_CANDIDATES as u8 {
            let (cands, others, k) = (make_cands(n), u32::from(n) - 1, usize::from(n));
            for base in [1u32, 19_661, 32_768, 45_875, one - 1, one] {
                let p = base_priors(&cands, base).expect("prior");
                assert_eq!((p.n, p.p[0]), (n, base.min(one - others)));
                assert!(p.p[1..k].iter().all(|&x| x >= 1 && x == p.p[1]));
                assert!(p.p[..k].iter().sum::<u32>() <= one);
            }
        }
    }

    #[test]
    fn logits_priors_matches_softmax_and_splits_variants() {
        assert!(logits_priors(&make_cands(1), &[0, 65_536]).is_none());
        let mut cands = make_cands(3);
        // Two variants share code 1, one candidate has code 0.
        cands.c[0].code = 0;
        cands.c[1].code = 1;
        cands.c[2].code = 1;
        // code 1 has +1.0 (in base-2 Q16) over code 0 -> 2:1 probability ratio.
        let p = logits_priors(&cands, &[0, 65_536]).expect("priors");
        assert_eq!(p.n, 3);
        assert_eq!(p.p[1], p.p[2]);
        assert!(p.p[1] + p.p[2] > p.p[0]);
        assert!(p.p[..3].iter().sum::<u32>() <= ONE as u32);
    }
}
