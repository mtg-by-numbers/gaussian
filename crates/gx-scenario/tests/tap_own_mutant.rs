//! The tap-choice mutant kills its scenario at the fact the rule fixes
//! (CR 608.2d, 109.5): a choice of "any number of untapped creatures you
//! control" offers only the chooser's creatures, so a wrong engine that drops
//! the controller offers the opponent's too.

gx_alloc::install!();

use gx_scenario::run::engine::Mutation;
use gx_scenario::{ledger, run};

#[test]
fn a_choice_without_the_controller_offers_the_opponents_creature() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let file = "118/a-pick-of-creatures-to-tap-lists-your-own.scn";
    let path = root.join("scenarios").join(file);
    let clean = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(clean.outcome, run::Outcome::Pass, "{file}");
    let m = Mutation::scoped()
        .map(|(m, _, _)| m)
        .find(|m| format!("{m:?}") == "TapChoiceDropsController")
        .expect("the mutant is registered");
    let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
    let msg = format!("{:?}", r.outcome);
    assert!(matches!(r.outcome, run::Outcome::Fail(_)), "{file}: {msg}");
    assert!(msg.contains("not-offered") || msg.contains("offered"), "{file}: {msg}");
}
