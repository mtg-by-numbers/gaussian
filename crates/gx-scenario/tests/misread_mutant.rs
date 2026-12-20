//! The misread mutant kills both of its scenarios (CR 110.4a, 603.2c, 608.2k,
//! 400.7j): a wrong engine that reads "a permanent card" as any card, or "that
//! card" a cost moved as the source, fails each at the fact the rule fixes.

gx_alloc::install!();

use gx_scenario::run::engine::Mutation;
use gx_scenario::{ledger, run};

#[test]
fn both_readings_fail_on_the_wrong_engine() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let m = Mutation::scoped()
        .map(|(m, _, _)| m)
        .find(|m| format!("{m:?}") == "CardMisreadKept")
        .expect("the mutant is registered");
    for file in [
        "110/a-trigger-on-permanent-cards-ignores-an-instant.scn",
        "608/a-creature-sacrificed-as-a-cost-returns-at-the-next-end-step.scn",
    ] {
        let path = root.join("scenarios").join(file);
        let clean = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
        assert_eq!(clean.outcome, run::Outcome::Pass, "{file}");
        let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
        assert!(matches!(r.outcome, run::Outcome::Fail(_)), "{file}: {:?}", r.outcome);
    }
}
