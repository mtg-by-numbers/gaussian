//! The fuse mutants (CR 702.102a-d, 608.2b) fail the scenarios of their rule
//! at an `[expect]` fact and leave every other fuse scenario passing.

gx_alloc::install!();

use gx_scenario::run::engine::Mutation;
use gx_scenario::{ledger, run};

const ORDER: &str = "fuse-a-fused-spell-pays-both-costs-and-resolves-left-then-right";
const VALUE: &str = "fuse-the-fused-spell-has-the-combined-mana-value";
const ZONE: &str = "fuse-is-not-offered-from-a-graveyard";
const LEFT_DEAD: &str =
    "fuse-a-fused-spell-whose-left-target-is-illegal-still-resolves-its-right-half";

/// Each mutant with the scenarios it must fail; every other `fuse-` file
/// under `scenarios/702` must still pass on it.
#[test]
fn each_fuse_mutant_kills_only_its_scenarios() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let mut files: Vec<_> = std::fs::read_dir(root.join("scenarios/702"))
        .expect("scenarios/702")
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension().is_some_and(|x| x == "scn")
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("fuse-"))
        })
        .collect();
    files.sort();
    assert!(files.len() >= 9, "{} fuse scenarios", files.len());
    let cases: [(&str, &[&str]); 4] = [
        ("FusedRightFirst", &[ORDER]),
        ("FusedOneHalfChars", &[VALUE]),
        ("FuseFromAnyZone", &[ZONE]),
        ("FusedSharedDeadMask", &[LEFT_DEAD]),
    ];
    for path in &files {
        let stem = path.file_stem().and_then(|s| s.to_str()).expect("stem");
        let clean = run::run_file(&root, path, &inputs.pin, &mut run::CoreEngine::new());
        assert_eq!(clean.outcome, run::Outcome::Pass, "{stem}");
    }
    for (name, killed) in cases {
        let m = Mutation::by_name(name).unwrap_or_else(|| panic!("no mutation {name}"));
        for path in &files {
            let stem = path.file_stem().and_then(|s| s.to_str()).expect("stem");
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
