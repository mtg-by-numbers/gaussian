//! The several-modes mutants kill their scenarios at the fact the rule
//! fixes, not by a refusal the wrong engine meets (CR 700.2a, 702.120a):
//! `ModesRunFirstOnly` leaves the later chosen mode's mill undone, and
//! `SurchargeFree` leaves the escalate surcharge in the pool.

gx_alloc::install!();

use gx_scenario::run::engine::Mutation;
use gx_scenario::{ledger, run};

/// The mutation whose name is `name`.
fn mutation(name: &str) -> Mutation {
    Mutation::all()
        .map(|(m, _)| m)
        .find(|m| format!("{m:?}").contains(name))
        .unwrap_or_else(|| panic!("no mutation {name}"))
}

#[test]
fn several_modes_mutants_fail_at_the_fact_they_break() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let cases = [
        ("ModesRunFirstOnly", "700/choose-two-modes.scn", "Zone"),
        (
            "SurchargeFree",
            "702/escalate-charges-per-extra-mode.scn",
            "Pool",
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
