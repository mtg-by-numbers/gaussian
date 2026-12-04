//! `sim`: the search loop over real four-seat Commander roots (the game of
//! `tests/fair.rs`, played by `Heuristic`), and what it must hold:
//! - the same inputs give the same `Outcome`, in a fresh searcher too (a);
//! - the root is read, never written (b);
//! - a world's outcome does not move with what the searching seat cannot see,
//!   and does move with what it can (c);
//! - a driver's `Stop` gives the base answer, a simulation budget does not
//!   (d);
//! - a run allocates nothing (e);
//! - the leaf's units: the pot, the draw, the seat that left, the table, seat
//!   symmetry, monotonicity (f);
//! - no root is refused or stalls (g);
//! - 100 simulations of every root fit the test budget (h).
//!
//! The children carry the leaf's units (`sim/leaf.rs`), the fairness test
//! (`sim/fair.rs`), the counters and the budget (`sim/cost.rs`) and held
//! worlds (`sim/rotate.rs`).

gx_alloc::install!();

#[path = "sim/cost.rs"]
mod cost;
#[path = "sim/fair.rs"]
mod fair;
#[path = "sim/leaf.rs"]
mod leaf;
#[path = "sim/perm.rs"]
mod perm;
#[path = "sim/roots.rs"]
mod roots;
#[path = "sim/rotate.rs"]
mod rotate;

use gx_policy::Policy;
use gx_search::sim::flat::{Outcome, Searcher};
use gx_search::sim::{Config, Never, Root, SearchCtx, Stop};
use gx_view::ce::part::Program;

/// The decision seed every test searches at, unless it says otherwise.
const SEED: u64 = 0x5eed_12b0;

/// A root's outcome under `cfg`, with `Never` as the stop.
pub fn outcome<P: Policy + Clone>(
    s: &mut Searcher<'_, P>,
    r: &roots::Root,
    program: &dyn Program,
    seed: u64,
    cfg: &Config,
) -> Outcome {
    let root = Root::new(&r.g, &r.d, program, r.dec, &r.codes);
    s.run(&root, &SearchCtx { seed }, cfg, &mut Never)
}

/// A [`Stop`] that fires once `k` simulations are done.
struct After(u32);

impl Stop for After {
    fn stop(&mut self, sims_done: u32) -> bool {
        sims_done >= self.0
    }
}

/// (a) The same inputs, twice, and in a fresh searcher.
#[test]
fn same_inputs_give_the_same_outcome() {
    let Some(fx) = roots::build() else {
        return;
    };
    let cfg = Config::DEFAULT;
    let mut s = Searcher::new(fx.program());
    let mut fresh = Searcher::new(fx.program());
    for (i, r) in fx.roots.iter().enumerate() {
        let one = outcome(&mut s, r, fx.program(), SEED, &cfg);
        let two = outcome(&mut s, r, fx.program(), SEED, &cfg);
        assert_eq!(one, two, "root {i}: the same searcher, twice");
        let elsewhere = outcome(&mut fresh, r, fx.program(), SEED, &cfg);
        assert_eq!(one, elsewhere, "root {i}: a fresh searcher");
        assert!(one.sims > 0, "root {i}: no simulations");
        assert!(
            one.decisions > 0,
            "root {i}: the walk answered nothing: {:?}",
            one
        );
    }
}

/// (b) The root store and its `derived` come back as they were.
#[test]
fn a_run_leaves_the_root_as_it_found_it() {
    let Some(fx) = roots::build() else {
        return;
    };
    let cfg = Config::DEFAULT;
    let mut s = Searcher::new(fx.program());
    for (i, r) in fx.roots.iter().enumerate() {
        let before = Box::new(*r.g);
        let before_d = Box::new(*r.d);
        let o = outcome(&mut s, r, fx.program(), SEED, &cfg);
        assert_eq!(o.failures(), 0, "root {i}: {o:?}");
        assert!(
            roots::same_store(&before, &r.g),
            "root {i}: the root store changed"
        );
        assert!(*before_d == *r.d, "root {i}: the root `derived` changed");
    }
}

/// (d) A wall cap gives the base answer; a simulation budget does not.
#[test]
fn a_stop_gives_the_base_answer_and_a_budget_does_not() {
    let Some(fx) = roots::build() else {
        return;
    };
    let mut s = Searcher::new(fx.program());
    let k = 3;
    let cfg = Config {
        sims: 10,
        ..Config::DEFAULT
    };
    for (i, r) in fx.roots.iter().take(4).enumerate() {
        let root = Root::new(&r.g, &r.d, fx.program(), r.dec, &r.codes);
        let full = s.run(&root, &SearchCtx { seed: SEED }, &cfg, &mut Never);
        assert_eq!(full.sims, cfg.sims, "root {i}: the whole budget");
        assert!(!full.stopped, "root {i}: no stop fired");

        let cut = s.run(&root, &SearchCtx { seed: SEED }, &cfg, &mut After(k));
        assert!(cut.stopped, "root {i}: the stop did not set `stopped`");
        assert_eq!(cut.sims, k, "root {i}: simulations before the stop");
        assert_eq!(
            cut.choice, cut.base,
            "root {i}: a stop plays the base answer"
        );
        assert_eq!(cut.base, full.base, "root {i}: the base answer moved");

        let budget = Config { sims: k, ..cfg };
        let exact = s.run(&root, &SearchCtx { seed: SEED }, &budget, &mut Never);
        assert_eq!(exact.sims, k, "root {i}: the budget was not spent");
        assert!(!exact.stopped, "root {i}: a spent budget is not a stop");
    }
}

/// (e) `run` allocates nothing.
#[test]
fn a_run_allocates_nothing() {
    let Some(fx) = roots::build() else {
        return;
    };
    let cfg = Config::DEFAULT;
    let mut s = Searcher::new(fx.program());
    for (i, r) in fx.roots.iter().enumerate() {
        let root = Root::new(&r.g, &r.d, fx.program(), r.dec, &r.codes);
        let armed = gx_alloc::check::arm();
        let o = s.run(&root, &SearchCtx { seed: SEED }, &cfg, &mut Never);
        let unscoped = armed.disarm();
        assert_eq!(unscoped, 0, "root {i}: the run allocated");
        assert!(o.sims > 0, "root {i}: no simulations");
    }
}

/// A root with one code has nothing to choose.
#[test]
fn a_single_code_root_returns_it() {
    let Some(fx) = roots::build() else {
        return;
    };
    let r = &fx.roots[0];
    let one = [r.codes[0]];
    let mut s = Searcher::new(fx.program());
    let root = Root::new(&r.g, &r.d, fx.program(), r.dec, &one);
    let o = s.run(
        &root,
        &SearchCtx { seed: SEED },
        &Config::DEFAULT,
        &mut Never,
    );
    assert_eq!(o.choice, 0);
    assert_eq!(o.sims, 0);
    assert_eq!(o.decisions, 0);
}
