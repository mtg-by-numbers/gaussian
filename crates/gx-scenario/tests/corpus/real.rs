//! The real engine's own pass over the corpus: one run of each scenario, each run
//! `Pass` or `NotImpl`, and each made by the real engine, not the dry one.

use super::runs;
use gx_scenario::run::{self, Outcome};

#[test]
fn every_scenario_runs_on_the_core_engine() {
    let (_, _, raw) = runs::clean();
    println!("real: {} scenarios", raw.len());
    assert!(!raw.is_empty(), "corpus has scenarios");
    for r in raw {
        assert!(
            matches!(r.outcome, Outcome::Pass | Outcome::NotImpl(_)),
            "{}: {:?}",
            r.path,
            r.outcome
        );
    }
}

#[test]
fn run_real_runs_every_scenario_on_the_core_engine() {
    let (root, _, results) = runs::clean();
    println!("run_real: {} scenarios", results.len());
    assert_eq!(results.len(), run::files(root).len());
    assert!(!results.is_empty(), "corpus has scenarios");
    for r in results {
        assert_ne!(
            r.outcome,
            Outcome::Dry,
            "{}: run_real must use the real engine",
            r.path
        );
    }
}
