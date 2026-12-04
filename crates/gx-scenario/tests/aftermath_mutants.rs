//! The aftermath mutants (CR 702.127a) fail the scenarios of their rule at an
//! `[expect]` fact and leave every other aftermath scenario passing.

gx_alloc::install!();

use gx_scenario::run::engine::Mutation;
use gx_scenario::{ledger, run};

const RESOLVES: &str = "aftermath-half-is-cast-from-the-graveyard-and-exiled-as-it-resolves";
const COUNTERED: &str = "aftermath-countered-spell-is-exiled";
const COPY: &str = "aftermath-copy-of-a-spell-is-not-exiled";
const HAND: &str = "aftermath-from-a-hand-only-the-first-half-is-offered";
const BOUNCED: &str = "aftermath-spell-returned-to-its-owners-hand-is-exiled";

/// Each mutant with the scenarios it must fail; every other `aftermath-`
/// file under `scenarios/702` must still pass on it.
#[test]
fn each_aftermath_mutant_kills_only_its_scenarios() {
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
                    .is_some_and(|n| n.starts_with("aftermath-"))
        })
        .collect();
    files.sort();
    assert!(files.len() >= 8, "{} aftermath scenarios", files.len());
    let cases: [(&str, &[&str]); 3] = [
        // The copy and the returned-to-hand scenarios also end with the
        // aftermath spell in exile.
        (
            "AftermathToGraveyard",
            &[RESOLVES, COUNTERED, COPY, BOUNCED],
        ),
        ("AftermathFromHand", &[HAND]),
        ("GraveyardCastExitByMove", &[BOUNCED]),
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
