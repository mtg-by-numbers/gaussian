//! The M1Z-11 lane's mutants kill their scenario at the fact the rule fixes
//! (CR 508.7a, 506.4): a creature removed from combat still attacked the
//! player it was declared against, so the counter lands on it. Both wrong
//! engines lose that record and the creature goes without its counter.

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
fn the_m1_z11_mutants_fail_at_the_fact_they_break() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let file = "508/a-creature-that-attacked-you-still-did-after-it-left-combat.scn";
    let path = root.join("scenarios").join(file);
    let clean = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(clean.outcome, run::Outcome::Pass, "{file}");
    for name in ["AttackedUsesCurrentTarget", "AttackedClearedOnRemoval"] {
        let m = mutation(name);
        let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
        let msg = format!("{:?}", r.outcome);
        assert!(
            matches!(r.outcome, run::Outcome::Fail(_)),
            "{name} {file}: {msg}"
        );
        assert!(msg.contains("Power"), "{name} {file}: {msg}");
    }
}

/// M1Z-12: the attack-history count reads the declared defender, so a
/// reselected attacker still attacked the watcher's seat (CR 508.7a) and the
/// draw is not made; a count that followed the live target makes it.
#[test]
fn the_history_count_reads_the_declared_defender() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let file = "508/another-player-attacks-with-two-and-none-attacked-you.scn";
    let path = root.join("scenarios").join(file);
    let clean = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(clean.outcome, run::Outcome::Pass, "{file}");
    let m = mutation("AttackedUsesCurrentTarget");
    let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
    let msg = format!("{:?}", r.outcome);
    assert!(matches!(r.outcome, run::Outcome::Fail(_)), "{file}: {msg}");
    assert!(msg.contains("Count"), "{file}: {msg}");
}
