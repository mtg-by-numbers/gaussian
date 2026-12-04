//! The Saga mutants (CR 715.2d, 715.3a, 704.5s) fail the scenario of their rule
//! at an `[expect]` fact and leave every other Saga scenario passing.

gx_alloc::install!();

use gx_scenario::run::engine::Mutation;
use gx_scenario::{ledger, run};

const ENTERS: &str = "a-saga-enters-with-a-lore-counter-and-chapter-i-triggers";
const FOUR: &str = "a-four-chapter-saga-with-three-lore-counters-stays";
const OTHER_TRIGGER: &str = "a-sagas-non-chapter-trigger-on-the-stack-does-not-keep-it";

/// Each mutant with the scenarios it must fail; every other Saga scenario
/// (`scenarios/715` and the one under `scenarios/704`) must still pass on it.
#[test]
fn each_saga_mutant_kills_only_its_scenario() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let mut files: Vec<_> = std::fs::read_dir(root.join("scenarios/715"))
        .expect("scenarios/715")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "scn"))
        .collect();
    files.push(root.join(format!("scenarios/704/{OTHER_TRIGGER}.scn")));
    files.sort();
    assert!(files.len() >= 11, "{} Saga scenarios", files.len());
    let cases: [(&str, &[&str]); 3] = [
        ("SagaNoEntryCounter", &[ENTERS]),
        ("FinalChapterIsThree", &[FOUR]),
        ("SagaHeldByAnyTrigger", &[OTHER_TRIGGER]),
    ];
    for (name, killed) in cases {
        let m = Mutation::by_name(name).unwrap_or_else(|| panic!("no mutation {name}"));
        for path in &files {
            let stem = path.file_stem().and_then(|s| s.to_str()).expect("stem");
            let clean = run::run_file(&root, path, &inputs.pin, &mut run::CoreEngine::new());
            assert_eq!(clean.outcome, run::Outcome::Pass, "{stem}");
            let r = run::run_file(&root, path, &inputs.pin, &mut run::CoreEngine::mutant(m));
            if killed.contains(&stem) {
                assert!(
                    matches!(r.outcome, run::Outcome::Fail(_)),
                    "{name} must fail {stem}: {:?}",
                    r.outcome
                );
            } else {
                assert_eq!(r.outcome, run::Outcome::Pass, "{name} must not fail {stem}");
            }
        }
    }
}
