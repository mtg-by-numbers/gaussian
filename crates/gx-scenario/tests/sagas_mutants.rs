//! The Saga mutants (CR 715.2d, 715.3a, 704.5s, 702.155) fail the scenario of their rule
//! at an `[expect]` fact and leave every other Saga scenario passing.

gx_alloc::install!();

use gx_scenario::run::engine::Mutation;
use gx_scenario::{ledger, run};

const ENTERS: &str = "a-saga-enters-with-a-lore-counter-and-chapter-i-triggers";
const FOUR: &str = "a-four-chapter-saga-with-three-lore-counters-stays";
const CHOOSES_THREE: &str = "read-ahead-choosing-chapter-3-triggers-only-chapter-iii-that-turn";
const LATER_COUNTER: &str = "read-ahead-a-lore-counter-later-that-turn-triggers-the-next-chapter";
const OFFERS: &str = "read-ahead-the-choice-offers-1-to-the-final-chapter-number";
const GAPPED: &str = "the-final-chapter-is-the-greatest-number-not-the-count-of-chapters";
const OTHER_TRIGGER: &str = "a-sagas-non-chapter-trigger-on-the-stack-does-not-keep-it";

/// Each mutant with the scenarios it must fail; every other Saga scenario
/// (`scenarios/715`, the one under `scenarios/704` and the read-ahead ones under
/// `scenarios/702`) must still pass on it. A four-chapter Saga capped at three
/// chapters is sacrificed at lore 3 (CR 704.5s), so `FinalChapterIsThree` also
/// fails the two read-ahead scenarios that use a four-chapter Saga.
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
    for stem in [CHOOSES_THREE, LATER_COUNTER, OFFERS] {
        files.push(root.join(format!("scenarios/702/{stem}.scn")));
    }
    files.sort();
    assert!(files.len() >= 14, "{} Saga scenarios", files.len());
    let cases: [(&str, &[&str]); 5] = [
        ("SagaNoEntryCounter", &[ENTERS]),
        ("FinalChapterIsThree", &[FOUR, CHOOSES_THREE, LATER_COUNTER]),
        ("SagaHeldByAnyTrigger", &[OTHER_TRIGGER]),
        ("ReadAheadIgnored", &[CHOOSES_THREE, LATER_COUNTER, OFFERS]),
        ("FinalChapterIsChapterCount", &[GAPPED]),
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
