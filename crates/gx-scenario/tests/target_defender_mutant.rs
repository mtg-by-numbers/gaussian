//! The target-defender mutant kills the scenario at the fact the rule fixes
//! (CR 115.1a, 115.1c, 508.1b, 508.7a): `TargetDefenderUnblockedOnly` fills
//! `Candidate::defender` only for `UNBLOCKED`, leaving `ATTACKING_SEAT` and
//! `ATTACKED_CONTROLLER_THIS_COMBAT` target filters unable to list attackers.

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
fn target_defender_unblocked_only_mutant_kills_attacking_you_target_scenario() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let file = "508/an-activated-ability-targets-a-creature-attacking-you.scn";
    let path = root.join("scenarios").join(file);
    let clean = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(
        clean.outcome,
        run::Outcome::Pass,
        "{file}: {:?}",
        clean.outcome
    );
    let m = mutation("TargetDefenderUnblockedOnly");
    let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
    assert!(
        matches!(r.outcome, run::Outcome::Fail(_)),
        "{file}: {:?}",
        r.outcome
    );
}
