//! The coloured-only cost reduction's wrong engines die at the fact the rule
//! fixes (CR 601.2f, 118.7): no generic mana is lowered by it, and it is taken
//! before the ordinary reductions.

gx_alloc::install!();

use gx_scenario::run::engine::Mutation;
use gx_scenario::{ledger, run};

fn killed(file: &str, name: &str) {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let path = root.join("scenarios").join(file);
    let clean = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(clean.outcome, run::Outcome::Pass, "{file}");
    let m = Mutation::scoped()
        .map(|(m, _, _)| m)
        .find(|m| format!("{m:?}") == name)
        .expect("the mutant is registered");
    let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
    let msg = format!("{:?}", r.outcome);
    assert!(matches!(r.outcome, run::Outcome::Fail(_)), "{file}: {msg}");
}

#[test]
fn a_surplus_that_lowers_generic_is_caught() {
    killed(
        "601/a-coloured-only-reduction-never-lowers-generic.scn",
        "ColourOnlyReducesGeneric",
    );
}

#[test]
fn a_reduction_taken_last_is_caught() {
    killed(
        "601/a-coloured-only-reduction-is-taken-before-the-others.scn",
        "ColourOnlyTakenLast",
    );
}
