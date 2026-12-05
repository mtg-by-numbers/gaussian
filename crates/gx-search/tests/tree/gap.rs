//! (l) the exact gap stop (`Config::stop_early`, gorge's `GapStop`).
//!
//! Every simulation adds at most one visit to one root edge, and a tie goes
//! to candidate order, so once the most-visited root edge leads the runner-up
//! by more visits than remain, no remaining simulation can change the choice.
//! The stop is exact: the choice is the one the full budget would make, and
//! the run says it ended that way (`Outcome::stopped_early`). On the ten
//! fixture roots it skips about 40% of the simulations.

use gx_search::sim::{Config, MAX_CANDIDATES};
use gx_search::tree::{Outcome, Searcher};

use super::{SEED, outcome, roots};

/// The root's outcome with `stop_early` `on` or off.
fn run(
    s: &mut Searcher<'_>,
    r: &roots::Root,
    program: &dyn gx_view::ce::part::Program,
    seed: u64,
    sims: u32,
    on: bool,
) -> Outcome {
    let cfg = Config {
        sims,
        stop_early: on,
        ..Config::DEFAULT
    };
    outcome(s, r, program, seed, &cfg)
}

/// The root's largest and second-largest edge visits (0 with one edge).
fn leader_and_runner(o: &Outcome) -> (u32, u32) {
    let (mut first, mut second) = (0u32, 0u32);
    for &n in &o.root_visits[..usize::from(o.root_n.min(MAX_CANDIDATES as u8))] {
        if n > first {
            second = first;
            first = n;
        } else if n > second {
            second = n;
        }
    }
    (first, second)
}

/// The gap stop never changes a choice: at 100 and 400 simulations, three
/// seeds and every fixture root, the gapped run picks the full run's action
/// and variant, spends no more than the budget, and (when it stops) leaves a
/// leader the remaining simulations could not have caught. One seed a test,
/// each in its own Bazel shard (`tree_a`..`tree_c`): the sweep is most of the
/// `tree` target's time.
#[test]
fn the_gap_stop_keeps_every_choice_shard_a() {
    keeps_every_choice(0);
}

/// The second seed of [`the_gap_stop_keeps_every_choice_shard_a`].
#[test]
fn the_gap_stop_keeps_every_choice_shard_b() {
    keeps_every_choice(1);
}

/// The third seed of [`the_gap_stop_keeps_every_choice_shard_a`].
#[test]
fn the_gap_stop_keeps_every_choice_shard_c() {
    keeps_every_choice(2);
}

/// The sweep at seed `SEED + k`.
fn keeps_every_choice(k: u64) {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let (mut stopped, mut runs) = (0u32, 0u32);
    let mut s = Searcher::new(fx.program());
    for (i, r) in fx.all().enumerate() {
        {
            let seed = SEED + k;
            for sims in [100, 400] {
                let a = run(&mut s, r, fx.program(), seed, sims, false);
                let b = run(&mut s, r, fx.program(), seed, sims, true);
                runs += 1;
                assert_eq!(
                    (a.choice, a.variant),
                    (b.choice, b.variant),
                    "root {i} ({}), seed {seed}, {sims} sims: the gap stop changed the choice",
                    r.label
                );
                assert!(
                    b.sims <= sims,
                    "root {i} ({}): {} sims over the budget {sims}",
                    r.label,
                    b.sims
                );
                if b.stopped_early {
                    stopped += 1;
                    let (first, second) = leader_and_runner(&b);
                    assert!(
                        first - second > sims - b.sims,
                        "root {i} ({}), seed {seed}, {sims} sims: stopped with leader {first}, \
                         runner-up {second} and {} simulations left",
                        r.label,
                        sims - b.sims
                    );
                }
            }
        }
    }
    eprintln!(
        "tree: (l) gap stop, seed +{k}: {stopped} of {runs} runs ended early, no choice moved"
    );
}

/// The gap stop pays: over the fixture roots at `Config::DEFAULT`, the
/// simulations run with it on are at most 80% of the runs with it off.
#[test]
fn the_gap_stop_saves_simulations() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let (mut all, mut early, mut fired) = (0u64, 0u64, 0u32);
    let mut s = Searcher::new(fx.program());
    for r in fx.all() {
        let a = run(&mut s, r, fx.program(), SEED, Config::DEFAULT.sims, false);
        let b = run(&mut s, r, fx.program(), SEED, Config::DEFAULT.sims, true);
        all += u64::from(a.sims);
        early += u64::from(b.sims);
        if b.stopped_early {
            fired += 1;
        }
    }
    let saved = 100.0 * (all - early) as f64 / all as f64;
    eprintln!(
        "tree: (l) gap stop at {} sims: {early} of {all} simulations run ({saved:.1}% saved), \
         fired on {fired} roots",
        Config::DEFAULT.sims
    );
    assert!(
        early * 100 <= all * 80,
        "the gap stop saved too little: {early} of {all} simulations"
    );
    assert!(fired > 0, "the gap stop never fired");
}
