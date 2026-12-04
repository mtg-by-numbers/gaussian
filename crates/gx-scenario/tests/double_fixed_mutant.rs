//! `DoubleReadsLive` multiplies the layers' running value instead of giving
//! the +X/+Y fixed as the doubling begins; both doubling scenarios pass on the
//! real engine and fail on an `[expect]` under it (CR 701.10d, 611.2c).

gx_alloc::install!();

use gx_scenario::dsl;
use gx_scenario::ledger::{Pin, root};
use gx_scenario::run::engine::Mutation;
use gx_scenario::run::{self, CoreEngine, Outcome};

#[test]
fn a_live_double_is_killed_by_the_doubling_scenarios() {
    let base = root().expect("repo root");
    let pin = Pin::parse("701.10d\n611.2c\n613.4c\n");
    let m = Mutation::by_name("DoubleReadsLive").expect("DoubleReadsLive");
    for rel in [
        "scenarios/701/doubling-a-creature-with-a-counter-reads-its-full-size.scn",
        "scenarios/701/a-doubling-bonus-is-fixed-when-it-resolves.scn",
    ] {
        let text = std::fs::read_to_string(base.join(rel)).expect(rel);
        let sc = dsl::parse(&text).unwrap_or_else(|e| panic!("{rel}: {e:?}"));
        assert_eq!(run::run(&sc, &pin, &mut CoreEngine::new()), Outcome::Pass);
        let out = run::run(&sc, &pin, &mut CoreEngine::mutant(m));
        assert!(matches!(out, Outcome::Fail(_)), "{rel}: {out:?}");
    }
}
