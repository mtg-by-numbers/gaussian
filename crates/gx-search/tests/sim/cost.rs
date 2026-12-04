//! (g) and (h): no root is refused or stalls, and 100 simulations of each of
//! the eight roots fit the test budget — with the mean decisions walked and
//! turns crossed printed per simulation.
//!
//! A refused or stalled simulation is counted, never silent (the audit's
//! lesson: a hosted search once refused every root without saying so), so the
//! failure here names the root and the counter. The wall-clock budget is the
//! gate's `test-times` step, which times this test: search itself reads no
//! clock (`clippy.toml`), so the means printed here are what it can report.

use gx_search::sim::{Config, Never, Root, SearchCtx};

use super::roots;

#[test]
fn no_root_is_refused_or_stalls_and_the_budget_holds() {
    let Some(fx) = roots::build() else {
        return;
    };
    let cfg = Config::DEFAULT;
    let mut s = gx_search::sim::flat::Searcher::new(fx.program());
    let mut sims = 0u64;
    let (mut decisions, mut turns) = (0u64, 0u64);
    let mut bad = Vec::new();
    for (i, r) in fx.roots.iter().enumerate() {
        let root = Root::new(&r.g, &r.d, fx.program(), r.dec, &r.codes);
        let o = s.run(&root, &SearchCtx { seed: super::SEED }, &cfg, &mut Never);
        eprintln!(
            "sim: root {i} ({}): codes {} cut {} base {} choice {} sims {} capped {} scored {:?}",
            r.label,
            r.codes.len(),
            o.cut,
            o.base,
            o.choice,
            o.sims,
            o.capped,
            o.scored
        );
        sims += u64::from(o.sims);
        decisions += o.decisions;
        turns += o.turns;
        assert_eq!(
            o.sims, cfg.sims,
            "root {i} ({}): not the whole budget",
            r.label
        );
        assert_eq!(
            o.scored.iter().map(|&n| u64::from(n)).sum::<u64>()
                + u64::from(o.stalled)
                + u64::from(o.refused_mark)
                + u64::from(o.refused_list),
            u64::from(o.sims),
            "root {i} ({}): a simulation is scored, stalled or refused",
            r.label
        );
        if o.failures() > 0 {
            bad.push(format!(
                "root {i} ({}): refused_mark {}, refused_list {}, stalled {}",
                r.label, o.refused_mark, o.refused_list, o.stalled
            ));
        }
    }
    eprintln!(
        "sim: (h) {} roots x {} sims: {:.1} decisions walked and {:.1} turns crossed per simulation",
        fx.roots.len(),
        cfg.sims,
        decisions as f64 / sims as f64,
        turns as f64 / sims as f64,
    );
    assert!(bad.is_empty(), "refused or stalled: {bad:#?}");
}
