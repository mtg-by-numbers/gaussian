//! The review-fix wrong engines fail at the fact they break: a second
//! "tapped for mana" row is not heard (CR 106.12a, 605.4a).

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
fn the_revfix_b1_mutants_fail_at_the_fact_they_break() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let cases = [(
        "ForManaFirstRowOnly",
        "605/two-tapped-for-mana-triggers-each-add-mana.scn",
        "Pool",
    )];
    for (name, file, want) in cases {
        let path = root.join("scenarios").join(file);
        let clean = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
        assert_eq!(clean.outcome, run::Outcome::Pass, "{file}");
        let m = mutation(name);
        let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
        let msg = format!("{:?}", r.outcome);
        assert!(
            matches!(r.outcome, run::Outcome::Fail(_)),
            "{name} {file}: {msg}"
        );
        assert!(msg.contains(want), "{name} {file}: {msg}");
    }
}
