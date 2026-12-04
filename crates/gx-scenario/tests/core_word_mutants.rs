//! The CORE-3 lane's mutants kill their scenarios at the fact the rule fixes
//! (CR 607.2f, 607.2m, 614.12b): an ability anchored to a word an object did
//! not choose does not function, and one object's choice never stands in for
//! another's.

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
fn the_core_word_mutants_fail_at_the_fact_they_break() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let cases = [
        // Both anchored abilities fire although only one word was chosen.
        (
            "AnchorIgnored",
            "607/an-anchored-trigger-follows-the-chosen-word.scn",
            "Life",
        ),
        // One choice serves both objects, so the second keeps its abilities
        // turned off.
        (
            "ChosenWordShared",
            "607/each-object-reads-its-own-word.scn",
            "Life",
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

/// CR 702.21a: a layer-6 grant carries its ward code in the byte above the
/// keyword bits, so dropping that byte leaves no ward and both ward scenarios
/// fail their first granted-ward fact.
#[test]
fn granted_ward_ignored_drops_the_ward_grant() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let m = mutation("GrantedWardIgnored");
    for file in [
        "702/ward-respects-layer-six-timestamps-and-removal.scn",
        "702/a-ward-granted-after-a-removal-still-applies.scn",
    ] {
        let path = root.join("scenarios").join(file);
        let clean = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
        assert_eq!(clean.outcome, run::Outcome::Pass, "{file}");
        let (r, cause) =
            run::run_file_traced(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
        let line = run::verdict_line(&r, cause);
        assert!(
            matches!(r.outcome, run::Outcome::Fail(_)),
            "GrantedWardIgnored {file}: {line}"
        );
    }
}
