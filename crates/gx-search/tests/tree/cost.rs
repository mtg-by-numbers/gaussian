//! (h) allocation and (j) the budget.
//!
//! (h) Armed around a fresh searcher's first `run`: no allocation outside a
//! signed scope, and the `search.node` bytes within SG1's formula; armed
//! around a second `run` at the same budget: no allocation at all. The scope
//! counters are process-wide, so this test holds [`super::GATE`] for writing.
//!
//! (j) 100 simulations of each root fit the test budget (the gate's
//! `test-times` step times it: search reads no clock), with the means per
//! simulation printed.

use gx_alloc::check::{self, lookup};
use gx_search::sim::{Config, Never, Root, SearchCtx};
use gx_search::tree::Searcher;
use gx_search::tree::node::formula_bytes;

use super::roots;

#[test]
fn a_first_run_allocates_only_the_signed_slabs_and_a_second_nothing() {
    gx_alloc::alone!();
    let _g = super::GATE.write().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let node = lookup("search.node");
    let cfg = Config::DEFAULT;
    for (i, r) in fx.all().enumerate() {
        let mut s = Searcher::new(fx.program());
        let root = Root::new(&r.g, &r.d, fx.program(), r.dec, &r.codes);
        let cx = SearchCtx { seed: super::SEED };
        let (a0, b0) = check::counters(node);
        let armed = check::arm();
        let first = s.run(&root, &cx, &cfg, &mut Never);
        let unscoped = armed.disarm();
        let (a1, b1) = check::counters(node);
        eprintln!(
            "tree: (h) root {i} ({}): first run: {unscoped} unscoped, search.node {} allocations \
             {} bytes, formula at {} sims {} bytes",
            r.label,
            a1 - a0,
            b1 - b0,
            cfg.sims,
            formula_bytes(cfg.sims)
        );
        assert_eq!(
            unscoped, 0,
            "root {i}: the first run allocated outside a scope"
        );
        assert!(
            (b1 - b0) as usize <= formula_bytes(cfg.sims),
            "root {i}: search.node bytes {} over the formula's {}",
            b1 - b0,
            formula_bytes(cfg.sims)
        );
        assert!(first.searched, "root {i}: not searched: {first:?}");
        let armed = check::arm();
        let second = s.run(&root, &cx, &cfg, &mut Never);
        let unscoped = armed.disarm();
        let (a2, b2) = check::counters(node);
        assert_eq!(unscoped, 0, "root {i}: the second run allocated");
        assert_eq!(
            (a2, b2),
            (a1, b1),
            "root {i}: the second run grew the slabs"
        );
        assert_eq!(
            first, second,
            "root {i}: the reused slabs changed the outcome"
        );
    }
}

#[test]
fn a_hundred_simulations_of_every_root_fit_the_budget_shard_d() {
    gx_alloc::alone!();
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let cfg = Config::DEFAULT;
    let mut s = Searcher::new(fx.program());
    let (mut top_share, mut uniform) = (0.0f64, 0.0f64);
    let (mut sims, mut depth, mut decisions, mut replayed, mut turns) =
        (0u64, 0u64, 0u64, 0u64, 0u64);
    for (i, r) in fx.all().enumerate() {
        let root = Root::new(&r.g, &r.d, fx.program(), r.dec, &r.codes);
        let o = s.run(&root, &SearchCtx { seed: super::SEED }, &cfg, &mut Never);
        eprintln!(
            "tree: root {i} ({}): codes {} root candidates {} visits {:?} base {} choice {} \
             variant {:?} nodes {} max_depth {} scored {} capped {} diverged {} cut {} \
             macro_failed {} raw_keyed {} failures {}",
            r.label,
            r.codes.len(),
            o.root_n,
            &o.root_visits[..usize::from(o.root_n)],
            o.base,
            o.choice,
            o.variant,
            o.nodes,
            o.max_depth,
            o.scored,
            o.capped,
            o.diverged,
            o.cut,
            o.macro_failed,
            o.raw_keyed,
            o.failures()
        );
        assert!(o.sims <= cfg.sims, "root {i} ({}): {o:?}", r.label);
        assert!(
            o.sims == cfg.sims || o.stopped_early,
            "root {i} ({}): neither the whole budget nor the gap stop: {o:?}",
            r.label
        );
        assert_eq!(o.scored + o.failures(), o.sims, "root {i}: {o:?}");
        assert_eq!(o.failures(), 0, "root {i} ({}): {o:?}", r.label);
        // Every scored leaf is binned once by depth and once by decisions
        // (evalmix C08), and each played at least one root edge.
        let binned = |h: &[u32]| h.iter().sum::<u32>();
        assert_eq!(binned(&o.leaf_points), o.scored, "root {i}: {o:?}");
        assert_eq!(binned(&o.leaf_decisions), o.scored, "root {i}: {o:?}");
        assert_eq!(o.leaf_points[0], 0, "root {i}: a leaf at the root: {o:?}");
        assert_eq!(
            o.leaf_decisions[0], 0,
            "root {i}: a leaf with no decision: {o:?}"
        );
        assert!(o.next_turn <= o.scored, "root {i}: {o:?}");
        sims += u64::from(o.sims);
        depth += u64::from(o.max_depth);
        decisions += o.decisions;
        replayed += o.replayed;
        turns += o.turns;
        let top = o.root_visits.iter().copied().max().unwrap_or(0);
        top_share += f64::from(top) / f64::from(o.scored.max(1));
        uniform += 1.0 / f64::from(o.root_n.max(1));
    }
    let roots = fx.all().count() as f64;
    eprintln!(
        "tree: (j) root-visit concentration: mean top-edge share {:.3} (uniform would be {:.3})",
        top_share / roots,
        uniform / roots
    );
    eprintln!(
        "tree: (j) {roots} roots x {} sims: mean max_depth {:.2} per root; per simulation \
         {:.1} decisions walked, {:.2} replayed, {:.2} turns crossed",
        cfg.sims,
        depth as f64 / roots,
        decisions as f64 / sims as f64,
        replayed as f64 / sims as f64,
        turns as f64 / sims as f64,
    );
}
