//! Fast real-engine corpus pass for production mutation runs (no `run::prove`,
//! no ledger derivation). Each scenario runs once on a fresh `CoreEngine::new()`
//! and must be `Pass` or `NotImpl`.

gx_alloc::install!();

use gx_scenario::ledger::{self, Pin};
use gx_scenario::run::{self, Outcome};

#[test]
fn every_scenario_runs_on_the_core_engine() {
    let root = ledger::root().expect("repo root with tools/spike/cr-ids.txt");
    let ids = std::fs::read_to_string(root.join("tools/spike/cr-ids.txt"))
        .unwrap_or_else(|e| panic!("cr-ids: {e}"));
    let pin = Pin::parse(&ids);
    let raw = run::run_real(&root, &pin);
    assert!(!raw.is_empty(), "corpus has scenarios");
    for r in &raw {
        assert!(
            matches!(r.outcome, Outcome::Pass | Outcome::NotImpl(_)),
            "{}: {:?}",
            r.path,
            r.outcome
        );
    }
}
