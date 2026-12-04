//! The Adventure mutants (CR 716.3d, 903.8) fail the scenarios of their rule
//! at an `[expect]` fact and leave every other Adventure scenario passing.

gx_alloc::install!();

use gx_scenario::run::engine::Mutation;
use gx_scenario::{ledger, run};

const LAND: &str = "a-land-on-an-adventure-is-played-from-exile";
const COUNTERED: &str = "a-countered-adventure-goes-to-its-owners-graveyard";
const ILLEGAL: &str = "an-adventure-with-an-illegal-target-goes-to-its-owners-graveyard";
const COMMANDER: &str = "an-adventurer-commander-is-cast-as-its-adventure-from-the-command-zone";

/// Each mutant with the scenarios it must fail; every other file under
/// `scenarios/716` must still pass on it.
#[test]
fn each_adventure_mutant_kills_only_its_scenarios() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let mut files: Vec<_> = std::fs::read_dir(root.join("scenarios/716"))
        .expect("scenarios/716")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "scn"))
        .collect();
    files.sort();
    let cases: [(&str, &[&str]); 3] = [
        ("AdventureLandNotPlayable", &[LAND]),
        ("AdventureExiledUnresolved", &[COUNTERED, ILLEGAL]),
        // The commander's return scenario casts the Adventure from the
        // command zone too, so it fails with the cast scenario.
        (
            "CommandZoneNoInset",
            &[
                COMMANDER,
                "an-adventurer-commander-returns-to-the-command-zone-after-its-adventure",
            ],
        ),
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
