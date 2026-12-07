//! The resolving-targets mutant kills the scenario at the fact the rule fixes
//! (CR 608.2b): `ResolvingTargetsUnread` leaves a routine's filter blind to the
//! resolving object's targets, so a set naming the target holds nothing of it.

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
fn the_resolving_targets_unread_mutant_fails_the_named_target_scenario() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let file = "400/a-real-graveyard-ability-returns-itself-and-its-named-target-card.scn";
    let path = root.join("scenarios").join(file);
    let clean = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(
        clean.outcome,
        run::Outcome::Pass,
        "{file}: {:?}",
        clean.outcome
    );
    let m = mutation("ResolvingTargetsUnread");
    let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
    assert!(
        matches!(r.outcome, run::Outcome::Fail(_)),
        "{file}: {:?}",
        r.outcome
    );
}
