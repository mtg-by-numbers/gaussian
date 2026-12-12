//! The becomes-type mutant kills its scenario at the fact the rule fixes
//! (CR 205.1a, 613.1d): "becomes a <creature type>" sets the creature types, so a
//! wrong engine that adds the type leaves the target its own.

gx_alloc::install!();

use gx_scenario::run::engine::Mutation;
use gx_scenario::{ledger, run};

#[test]
fn an_added_type_leaves_the_target_its_own() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let file = "205/becoming-a-creature-type-replaces-the-creature-types.scn";
    let path = root.join("scenarios").join(file);
    let clean = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(clean.outcome, run::Outcome::Pass, "{file}");
    let m = Mutation::scoped()
        .map(|(m, _, _)| m)
        .find(|m| format!("{m:?}") == "BecomesTypeKeepsOthers")
        .expect("the mutant is registered");
    let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
    let msg = format!("{:?}", r.outcome);
    assert!(matches!(r.outcome, run::Outcome::Fail(_)), "{file}: {msg}");
    assert!(msg.contains("subtype"), "{file}: {msg}");
}
