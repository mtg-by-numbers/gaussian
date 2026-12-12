//! The wrong engines of "attacking you or a planeswalker you control" (CR
//! 508.1b, 506.4c) fail the four-seat scenario at the fact they break:
//! `AttackingWalkerNotCounted` never offers the attacker of the controller's
//! planeswalker, and `AttackingWalkerAnyController` offers the attacker of
//! another player's planeswalker too.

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
fn the_wrong_engines_fail_at_the_target_they_break() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let file = "508/attacking-you-or-your-planeswalker-is-a-legal-target.scn";
    let path = root.join("scenarios").join(file);
    let clean = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(clean.outcome, run::Outcome::Pass, "{file}");
    for (name, want) in [
        ("AttackingWalkerNotCounted", r#"Handle(\"b\")"#),
        ("AttackingWalkerAnyController", r#"Handle(\"d\")"#),
    ] {
        let m = mutation(name);
        let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
        let msg = format!("{:?}", r.outcome);
        assert!(matches!(r.outcome, run::Outcome::Fail(_)), "{name}: {msg}");
        assert!(msg.contains(want), "{name}: {msg}");
    }
}
