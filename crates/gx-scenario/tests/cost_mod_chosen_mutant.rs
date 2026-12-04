//! The cost-modifier chosen-type mutant kills its scenario at the fact the rule
//! fixes (CR 601.2f, 607.2): a modifier "of the chosen type" reads what its
//! permanent chose as it entered, so the spell of that type costs less.

gx_alloc::install!();

use gx_scenario::run::engine::Mutation;
use gx_scenario::{ledger, run};

#[test]
fn an_unread_choice_leaves_the_reduction_unapplied() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let file = "601/a-cost-reduction-reads-the-type-its-source-chose.scn";
    let path = root.join("scenarios").join(file);
    let clean = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(clean.outcome, run::Outcome::Pass, "{file}");
    let m = Mutation::scoped()
        .map(|(m, _, _)| m)
        .find(|m| format!("{m:?}") == "ChosenCostModUnfilled")
        .expect("the mutant is registered");
    let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
    let msg = format!("{:?}", r.outcome);
    assert!(matches!(r.outcome, run::Outcome::Fail(_)), "{file}: {msg}");
    assert!(msg.contains("Castable"), "{file}: {msg}");
}
