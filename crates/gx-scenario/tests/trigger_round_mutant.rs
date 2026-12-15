//! A trigger set off while the triggers are being put waits for every trigger
//! of the round (CR 603.3b): the wrong engine that lets it join the ordering
//! fails the scenario at its first fact.

gx_alloc::install!();

use gx_scenario::run::engine::Mutation;
use gx_scenario::{ledger, run};

#[test]
fn a_trigger_set_off_during_the_put_joining_the_order_fails_the_scenario() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let path = root
        .join("scenarios/603/a-trigger-set-off-while-triggers-are-put-waits-for-all-of-them.scn");
    let clean = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(clean.outcome, run::Outcome::Pass);
    let m = Mutation::scoped()
        .map(|(m, _, _)| m)
        .find(|m| format!("{m:?}").contains("TriggerDuringPutJoinsOrder"))
        .expect("the mutation");
    let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
    assert!(matches!(r.outcome, run::Outcome::Fail(_)), "{:?}", r.outcome);
}
