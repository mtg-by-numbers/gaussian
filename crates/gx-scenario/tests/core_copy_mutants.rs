//! The core-copy mutants kill their scenarios at the fact the rule fixes, not
//! by a refusal the wrong engine meets (CR 613.1a, 613.2, 613.2a, 707.2,
//! 707.3): `CopyPartIgnored` leaves the affected object its own colour,
//! `CopyLatestFirst` leaves the older copy in place, and
//! `CopyValueReadsPrinted` makes a copy of a copy the printed card.

gx_alloc::install!();

use gx_scenario::run::engine::Mutation;
use gx_scenario::{ledger, run};

/// The mutation whose name is `name`.
fn mutation(name: &str) -> Mutation {
    Mutation::all()
        .map(|(m, _)| m)
        .chain(Mutation::scoped().map(|(m, _, _)| m))
        .find(|m| format!("{m:?}").contains(name))
        .unwrap_or_else(|| panic!("no mutation {name}"))
}

#[test]
fn core_copy_mutants_fail_at_the_fact_they_break() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let cases = [
        (
            "CopyPartIgnored",
            "613/a-creature-becomes-a-copy-until-end-of-turn.scn",
            "colour bits",
        ),
        (
            "CopyLatestFirst",
            "613/copy-effects-apply-in-timestamp-order-before-face-down.scn",
            "names",
        ),
        (
            "CopyValueReadsPrinted",
            "613/a-copy-of-a-copied-creature-takes-the-copied-values.scn",
            "names",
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
