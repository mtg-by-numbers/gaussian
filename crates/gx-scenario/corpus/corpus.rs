//! Every scenario in the repo parses and dry-runs, every scenario runs on
//! gaussian's `CoreEngine` with no failure, and the ledger built from the
//! gaussian results shows `follows` for the ids those scenarios prove
//! (docs/hld/16-scenarios.md, "gaussian implements `Engine`"). Bazel declares
//! the inputs as data; Cargo finds them from CARGO_MANIFEST_DIR.

gx_alloc::install!();

use gx_scenario::{ledger, run};

#[test]
fn every_scenario_dry_runs_and_the_ledger_builds() {
    let root = ledger::root().expect("repo root with tools/spike/cr-ids.txt");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    assert!(
        inputs.pin.ids().len() > 3000,
        "pin has {} ids",
        inputs.pin.ids().len()
    );
    assert!(
        inputs.problems.is_empty(),
        "rule maps: {:?}",
        inputs.problems
    );
    assert_eq!(
        inputs.homes.len(),
        inputs.pin.ids().len(),
        "every id has a home"
    );

    let files = run::files(&root);
    assert!(files.len() >= 3, "found {} scenarios", files.len());
    let results: Vec<run::RunResult> = files
        .iter()
        .map(|p| run::run_file(&root, p, &inputs.pin, &mut run::DryEngine))
        .collect();
    for r in &results {
        assert_eq!(r.outcome, run::Outcome::Dry, "{}: {:?}", r.path, r.outcome);
    }
    assert!(
        results.iter().any(|r| r.seats == 4),
        "a four-seat scenario exists"
    );

    let rows = ledger::derive(&inputs.pin, &inputs.homes, &inputs.multi, &results);
    assert_eq!(rows.len(), inputs.pin.ids().len());
    assert!(
        rows.iter().all(|r| r.status != ledger::Status::Follows),
        "the dry engine proves nothing"
    );
    let cited = rows.iter().find(|r| r.id == "400.7").expect("400.7 row");
    assert_eq!(cited.dry, 1);
    let tsv = ledger::tsv(&rows);
    assert_eq!(tsv.lines().count(), rows.len() + 1);
}

/// CR 400.7, 119.5, 119.3 follow on gaussian; 101.4 and 121.3 need frames
/// (`control::choose`), so their scenarios are not-impl, never fail.
#[test]
fn the_corpus_runs_on_the_core_engine() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let results: Vec<run::RunResult> = run::files(&root)
        .iter()
        .map(|p| run::run_file(&root, p, &inputs.pin, &mut run::CoreEngine::new()))
        .collect();
    let outcome = |name: &str| {
        results
            .iter()
            .find(|r| r.name == name)
            .map(|r| r.outcome.clone())
            .unwrap_or_else(|| panic!("scenario {name}"))
    };
    for r in &results {
        assert!(
            matches!(r.outcome, run::Outcome::Pass | run::Outcome::NotImpl(_)),
            "{}: {:?}",
            r.path,
            r.outcome
        );
    }
    assert_eq!(outcome("moved-object-is-new"), run::Outcome::Pass);
    assert_eq!(outcome("set-life-is-gain-or-loss"), run::Outcome::Pass);
    assert!(matches!(
        outcome("apnap-each-player-sacrifices"),
        run::Outcome::NotImpl(_)
    ));
    assert!(matches!(
        outcome("draw-from-empty-library"),
        run::Outcome::NotImpl(_)
    ));

    let rows = ledger::derive(&inputs.pin, &inputs.homes, &inputs.multi, &results);
    let status = |id: &str| rows.iter().find(|r| r.id == id).map(|r| r.status);
    for id in ["400.7", "119.5", "119.3"] {
        assert_eq!(status(id), Some(ledger::Status::Follows), "CR {id}");
    }
    assert_ne!(status("101.4"), Some(ledger::Status::Follows));
}
