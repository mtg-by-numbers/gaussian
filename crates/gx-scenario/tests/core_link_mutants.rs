//! The CORE-2 lane's mutants kill their scenarios at the fact the rule fixes
//! (CR 607.1, 607.2a, 400.7): `ExiledWithAnySource` returns the other exiler's
//! cards, and `ExiledWithKeepsOldTag` keeps a returned exiler's old link.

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
fn the_core_link_mutants_fail_at_the_fact_they_break() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let cases = [
        (
            "ExiledWithAnySource",
            "607/each-exiler-returns-only-what-it-exiled.scn",
            "Zone",
        ),
        (
            "ExiledWithKeepsOldTag",
            "607/a-returned-exiler-is-a-new-object-with-no-exiles.scn",
            "Zone",
        ),
    ];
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
