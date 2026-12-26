//! Self-play randomness knobs (`Config::temp`, `Config::noise`,
//! `Config::sims_pool`): bit-identical defaults, determinism, diversity across
//! seeds, and zero hot-path allocations under `gx_alloc::check::arm()`.

use std::collections::BTreeSet;

use gx_search::sim::Config;
use gx_search::tree::Searcher;
use gx_search::tree::node::ONE;

use super::roots;
use super::{SEED, outcome};

/// Finds a searched root in `fx` where multiple root edges receive visits at
/// `sims` simulations.
fn multi_visit_root<'a>(
    fx: &'a roots::Fixture,
    tree: &mut Searcher<'_>,
    sims: u32,
) -> &'a roots::Root {
    let cfg = Config {
        sims,
        stop_early: false,
        ..Config::DEFAULT
    };
    for r in fx.all() {
        let o = outcome(tree, r, fx.program(), SEED, &cfg);
        let nonzero = o.root_visits[..usize::from(o.root_n)]
            .iter()
            .filter(|&&v| v > 0)
            .count();
        if o.searched && nonzero >= 2 {
            return r;
        }
    }
    panic!("no multi-visit root found in fixture");
}

#[test]
fn temp_is_bit_exact_when_zero_diverse_when_positive_and_zero_alloc() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let mut tree = Searcher::new(fx.program());
    let r = multi_visit_root(&fx, &mut tree, 24);

    // temp = 0 is 100% bit-identical to default.
    let base_cfg = Config {
        sims: 24,
        ..Config::DEFAULT
    };
    let explicit_zero = Config {
        temp: 0,
        ..base_cfg
    };
    assert_eq!(
        outcome(&mut tree, r, fx.program(), SEED, &base_cfg),
        outcome(&mut tree, r, fx.program(), SEED, &explicit_zero)
    );

    // temp > 0 is deterministic for the same seed, bypasses stop_early, and
    // produces diverse choices across seeds.
    let hot = Config {
        sims: 24,
        stop_early: true,
        temp: (ONE as u32) * 2, // temp = 2.0
        ..Config::DEFAULT
    };
    let a = outcome(&mut tree, r, fx.program(), SEED, &hot);
    let b = outcome(&mut tree, r, fx.program(), SEED, &hot);
    assert_eq!(a, b, "same seed must be deterministic");
    assert!(!a.stopped_early, "temp > 0 must bypass stop_early");
    assert_eq!(a.sims, 24);

    let mut choices = BTreeSet::new();
    for s in 0..32u64 {
        let o = outcome(&mut tree, r, fx.program(), SEED.wrapping_add(s), &hot);
        choices.insert(o.choice);
    }
    assert!(
        choices.len() >= 2,
        "expected diverse choices across seeds with temp=2.0, got {choices:?}"
    );

    // Zero heap allocations on the hot path after warmup.
    let _guard = gx_alloc::check::arm();
    let c = outcome(&mut tree, r, fx.program(), SEED.wrapping_add(99), &hot);
    assert!(c.searched);
}

#[test]
fn noise_is_bit_exact_when_zero_deterministic_diverse_and_zero_alloc() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let mut tree = Searcher::new(fx.program()).with_eval(super::no_base_prior());
    let r = multi_visit_root(&fx, &mut tree, 24);

    // noise = 0 is 100% bit-identical to default and leaves root_prior zero.
    let base_cfg = Config {
        sims: 24,
        ..Config::DEFAULT
    };
    let off = outcome(&mut tree, r, fx.program(), SEED, &base_cfg);
    assert!(off.root_prior.iter().all(|&p| p == 0));

    // noise > 0 populates root_prior summing to ONE, is deterministic per seed,
    // and varies across seeds.
    let noisy = Config {
        sims: 24,
        noise: (ONE as u32) / 4, // 0.25
        ..Config::DEFAULT
    };
    let a = outcome(&mut tree, r, fx.program(), SEED, &noisy);
    let b = outcome(&mut tree, r, fx.program(), SEED, &noisy);
    assert_eq!(a, b, "noise must be deterministic for the same seed");
    let n = usize::from(a.root_n);
    let sum: u32 = a.root_prior[..n].iter().sum();
    assert_eq!(
        sum,
        ONE as u32,
        "root_prior must sum to ONE: {:?}",
        &a.root_prior[..n]
    );
    assert!(a.root_prior[..n].iter().all(|&p| p >= 1));

    let other = outcome(&mut tree, r, fx.program(), SEED.wrapping_add(1), &noisy);
    assert_ne!(
        &a.root_prior[..n],
        &other.root_prior[..n],
        "different seeds should produce different noisy root priors"
    );

    // Zero heap allocations on the hot path after warmup.
    let _guard = gx_alloc::check::arm();
    let c = outcome(&mut tree, r, fx.program(), SEED.wrapping_add(77), &noisy);
    assert!(c.searched);
}

#[test]
fn sims_pool_is_deterministic_uses_pool_budgets_and_zero_alloc() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let mut tree = Searcher::new(fx.program());
    let r = multi_visit_root(&fx, &mut tree, 12);

    // sims_pool_len = 0 is 100% bit-identical to fixed sims.
    let fixed = Config {
        sims: 12,
        stop_early: false,
        ..Config::DEFAULT
    };
    let a = outcome(&mut tree, r, fx.program(), SEED, &fixed);
    assert_eq!(a.sims, 12);

    let pooled = Config {
        sims: 12,
        stop_early: false,
        sims_pool: [8, 16, 24, 0, 0, 0, 0, 0],
        sims_pool_len: 3,
        ..Config::DEFAULT
    };
    let first = outcome(&mut tree, r, fx.program(), SEED, &pooled);
    let again = outcome(&mut tree, r, fx.program(), SEED, &pooled);
    assert_eq!(first, again, "sims_pool must be deterministic per seed");

    // Warmup already reserved max(pool) = 24, so every subsequent seed runs
    // with zero allocations even if it selects a larger budget from the pool.
    let mut seen_mask = 0u8;
    {
        let _guard = gx_alloc::check::arm();
        for s in 0..24u64 {
            let o = outcome(&mut tree, r, fx.program(), SEED.wrapping_add(s), &pooled);
            let bit = match o.sims {
                8 => 1,
                16 => 2,
                24 => 4,
                other => panic!("unexpected sims: {other}"),
            };
            seen_mask |= bit;
        }
    }
    assert_eq!(
        seen_mask, 0b111,
        "expected all three pool budgets to be selected across 24 seeds, got mask {seen_mask:#b}"
    );
}

#[test]
fn urgency_is_bit_exact_when_zero_deterministic_and_zero_alloc() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let mut tree = Searcher::new(fx.program());
    let r = multi_visit_root(&fx, &mut tree, 16);

    let off = Config {
        sims: 16,
        stop_early: false,
        urgency: 0,
        ..Config::DEFAULT
    };
    let a = outcome(&mut tree, r, fx.program(), SEED, &off);
    let b = outcome(&mut tree, r, fx.program(), SEED, &off);
    assert_eq!(a, b);

    let on = Config {
        urgency: 3_277, // 0.05 * POT
        ..off
    };
    let first = outcome(&mut tree, r, fx.program(), SEED, &on);
    let again = {
        let _guard = gx_alloc::check::arm();
        outcome(&mut tree, r, fx.program(), SEED, &on)
    };
    assert_eq!(first, again, "urgency must be deterministic and zero-alloc");
}

#[test]
fn noise_alpha_and_fpu_are_off_by_default_deterministic_and_zero_alloc() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let mut tree = Searcher::new(fx.program());
    let r = multi_visit_root(&fx, &mut tree, 24);
    let base = Config {
        sims: 24,
        stop_early: false,
        ..Config::DEFAULT
    };
    let off = outcome(&mut tree, r, fx.program(), SEED, &base);

    // The concentration alone does nothing: there is no noise to shape.
    let idle = Config {
        noise_alpha: ONE as u32 / 4,
        ..base
    };
    assert_eq!(off, outcome(&mut tree, r, fx.program(), SEED, &idle));

    let noisy = |alpha| Config {
        noise: ONE as u32 / 4,
        noise_alpha: alpha,
        ..base
    };
    let one = outcome(&mut tree, r, fx.program(), SEED, &noisy(ONE as u32));
    let low = outcome(&mut tree, r, fx.program(), SEED, &noisy(ONE as u32 / 4));
    let n = usize::from(low.root_n);
    assert_eq!(low.root_prior[..n].iter().sum::<u32>(), ONE as u32);
    assert_ne!(low.root_prior, one.root_prior);

    // The reduction changes how the visits fall.
    let fpu = Config {
        fpu: ONE as u32,
        ..base
    };
    let cut = outcome(&mut tree, r, fx.program(), SEED, &fpu);
    assert_ne!(cut.root_visits, off.root_visits);

    let _guard = gx_alloc::check::arm();
    assert_eq!(low, outcome(&mut tree, r, fx.program(), SEED, &noisy(ONE as u32 / 4)));
    assert_eq!(cut, outcome(&mut tree, r, fx.program(), SEED, &fpu));
}

#[test]
fn reused_scratch_and_lazy_snaps_match_fresh_searcher_and_zero_alloc_on_repeat() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let mut reused = Searcher::new(fx.program());
    let r = multi_visit_root(&fx, &mut reused, 24);

    // Run with payment plans + lazy node cache enabled first to populate scratch/snaps.
    let planned = Config {
        sims: 24,
        stop_early: false,
        payment_plans: 4,
        node_cache: 16,
        ..Config::DEFAULT
    };
    let a_reused = outcome(&mut reused, r, fx.program(), SEED, &planned);
    let mut fresh_a = Searcher::new(fx.program());
    let a_fresh = outcome(&mut fresh_a, r, fx.program(), SEED, &planned);
    assert_eq!(a_reused, a_fresh, "planned search disagreed with fresh searcher");

    // Immediately follow with payment_plans=1 on the same Searcher so any stale
    // `sim_plans`/`sim_cands`/`sim_trail` or lazy `SnapBuf` mismatch would show up.
    let plain = Config {
        sims: 24,
        stop_early: false,
        payment_plans: 1,
        node_cache: 16,
        ..Config::DEFAULT
    };
    let b_reused = outcome(&mut reused, r, fx.program(), SEED.wrapping_add(1), &plain);
    let mut fresh_b = Searcher::new(fx.program());
    let b_fresh = outcome(&mut fresh_b, r, fx.program(), SEED.wrapping_add(1), &plain);
    assert_eq!(b_reused, b_fresh, "plain search after planned disagreed with fresh searcher");

    // Once lazy `SnapBuf` slots are materialized for this search, a repeat run allocates nothing.
    let _guard = gx_alloc::check::arm();
    let b_repeat = outcome(&mut reused, r, fx.program(), SEED.wrapping_add(1), &plain);
    assert_eq!(b_repeat, b_reused);
}
