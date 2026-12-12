//! The emblem lane's wrong lowerings fail the real-card scenarios at the fact
//! the rule fixes (CR 114.1, 114.4): an effect that makes no emblem leaves the
//! command zone empty, and an emblem whose ability does nothing buffs no one.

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

/// `file` passes clean and fails under `name` with `fact` in the message.
fn killed(name: &str, file: &str, fact: &str) {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let path = root.join("scenarios").join(file);
    let clean = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(clean.outcome, run::Outcome::Pass, "{file}: {:?}", clean.outcome);
    let m = mutation(name);
    let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
    let msg = format!("{:?}", r.outcome);
    assert!(matches!(r.outcome, run::Outcome::Fail(_)), "{file}: {msg}");
    assert!(msg.contains(fact), "{file}: {msg}");
}

#[test]
fn no_emblem_made_fails_at_the_command_zone() {
    for f in [
        "606/a-real-planeswalkers-static-emblem-outlives-its-maker.scn",
        "606/a-real-planeswalkers-triggered-emblem-outlives-its-maker.scn",
        "606/a-second-real-emblem-stacks-with-the-first.scn",
    ] {
        killed("RealEmblemNoneMade", f, "Command");
    }
}

#[test]
fn an_inert_emblem_ability_fails_at_the_stats_and_the_trigger() {
    for (f, fact) in [
        ("606/a-real-planeswalkers-static-emblem-outlives-its-maker.scn", "stats"),
        ("606/a-real-planeswalkers-triggered-emblem-outlives-its-maker.scn", "TriggerPend"),
        ("606/a-second-real-emblem-stacks-with-the-first.scn", "stats"),
    ] {
        killed("RealEmblemAbilityInert", f, fact);
    }
}
