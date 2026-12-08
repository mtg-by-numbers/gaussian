//! A decision's simulation budget and its root pick away from the most
//! visits: the seeded budget pool, the adaptive confidence-gated cap, and
//! visit-temperature sampling at the root. Kept in a child module of
//! `select` so that file stays under the line cap.
//!
//! Design: [`crate::tree::node`].
use gx_policy::seed;

use crate::sim::{Config, MAX_CANDIDATES, SEATS};
use crate::tree::node::{ONE, Priors};

/// Domain tag for deterministic root visit-temperature sampling.
const ROOT_TEMP: u64 = u64::from_be_bytes(*b"roottemp");

/// Domain tag for deterministic per-decision simulation budget selection.
const SIMS_POOL_TAG: u64 = u64::from_be_bytes(*b"simspool");

/// Default top-1 prior threshold for `adapt_fast_sims` (`0.85` in Q16).
const DEFAULT_ADAPT_TOP1: u64 = 55_706;

/// Adaptive confidence-gated budget: when `cfg.adapt_fast_sims > 0`, a root
/// net prior is available, the stack is empty, and the prior's top-1 share
/// meets `adapt_top1` (default `0.85`), caps this decision's budget to
/// `cfg.adapt_fast_sims`; otherwise keeps the full `sim_budget`.
pub(super) fn adapt_budget(
    cfg: &Config,
    sim_budget: u32,
    prior: Option<&Priors>,
    root_store: &crate::determinise::St,
) -> u32 {
    if cfg.adapt_fast_sims == 0 || cfg.adapt_fast_sims >= sim_budget {
        return sim_budget;
    }
    let Some(p) = prior else {
        return sim_budget;
    };
    if !root_store
        .zone_slots(gx_state::zone::stack(SEATS))
        .is_empty()
    {
        return sim_budget;
    }
    let n = usize::from(p.n).min(p.p.len());
    let (mut max_p, mut sum_p) = (0u64, 0u64);
    for &v in &p.p[..n] {
        let vu = u64::from(v);
        max_p = max_p.max(vu);
        sum_p = sum_p.saturating_add(vu);
    }
    let thresh = if cfg.adapt_top1 > 0 {
        u64::from(cfg.adapt_top1)
    } else {
        DEFAULT_ADAPT_TOP1
    };
    if sum_p > 0 && max_p.saturating_mul(ONE as u64) >= thresh.saturating_mul(sum_p) {
        cfg.adapt_fast_sims
    } else {
        sim_budget
    }
}

/// Returns `(sim_budget, reserve_sims)` for this decision: when `sims_pool_len`
/// is 0, both equal `cfg.sims`; otherwise `sim_budget` is deterministically
/// selected from `cfg.sims_pool[..len]` by `cx_seed` and `reserve_sims` is the
/// pool maximum so slab growth happens once on the first search.
pub(super) fn sim_budgets(cfg: &Config, cx_seed: u64) -> (u32, u32) {
    if cfg.sims_pool_len == 0 {
        return (cfg.sims, cfg.sims);
    }
    let len = usize::from(cfg.sims_pool_len).min(cfg.sims_pool.len());
    let idx = (seed::mix(cx_seed, SIMS_POOL_TAG) as usize) % len;
    let budget = cfg.sims_pool[idx];
    let max_sims = cfg.sims_pool[..len].iter().copied().max().unwrap_or(budget);
    (budget, max_sims)
}

/// Samples a root candidate index proportional to `visits[i]^(ONE / temp)`
/// deterministically from `cx_seed`, skipping zero-visit edges and falling
/// back to `best` if the weight sum is non-positive.
pub(super) fn sample_root_temp(visits: &[u32], temp: u32, cx_seed: u64, best: usize) -> usize {
    let max_v = f64::from(visits[best]);
    if max_v <= 0.0 {
        return best;
    }
    let inv_t = (ONE as f64) / f64::from(temp);
    let mut weights = [0.0f64; MAX_CANDIDATES];
    let mut sum = 0.0f64;
    let mut last_nz = best;
    for (i, &v) in visits.iter().enumerate() {
        if v == 0 {
            continue;
        }
        let w = (f64::from(v) / max_v).powf(inv_t);
        if w.is_finite() && w > 0.0 {
            weights[i] = w;
            sum += w;
            last_nz = i;
        }
    }
    if !(sum.is_finite() && sum > 0.0) {
        return best;
    }
    let r = seed::mix(cx_seed, ROOT_TEMP);
    let u = (r >> 11) as f64 * (1.0 / (1u64 << 53) as f64);
    let target = u * sum;
    let mut acc = 0.0f64;
    for (i, &w) in weights[..visits.len()].iter().enumerate() {
        if w == 0.0 {
            continue;
        }
        acc += w;
        if acc > target {
            return i;
        }
    }
    last_nz
}
