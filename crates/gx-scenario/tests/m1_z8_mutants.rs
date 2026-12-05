//! The M1Z-8 lane's mutant kills the scenario at the fact the rule fixes
//! (CR 603.4, 500.1): `WindowNotChecked` reads the step window as true in
//! every step, so the permanent entering in the declare blockers step
//! triggers.

gx_alloc::install!();

use gx_scenario::run::engine::Mutation;
use gx_scenario::{ledger, run};

/// The mutation whose name is `name`, scoped or not.
fn mutation(name: &str) -> Mutation {
    Mutation::all()
        .map(|(m, _)| m)
        .chain(Mutation::scoped().map(|(m, _, _)| m))
        .find(|m| format!("{m:?}") == name)
        .unwrap_or_else(|| panic!("no mutation {name}"))
}

#[test]
fn the_window_not_checked_mutant_fails_at_the_trigger_in_the_wrong_step() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let file = "603/a-trigger-on-entering-fires-only-in-the-declare-attackers-step.scn";
    let path = root.join("scenarios").join(file);
    let clean = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(
        clean.outcome,
        run::Outcome::Pass,
        "{file}: {:?}",
        clean.outcome
    );
    let m = mutation("WindowNotChecked");
    let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
    let msg = format!("{:?}", r.outcome);
    assert!(matches!(r.outcome, run::Outcome::Fail(_)), "{file}: {msg}");
    assert!(msg.contains("TriggerPend"), "{file}: {msg}");
}
