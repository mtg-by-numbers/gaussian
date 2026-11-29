//! Every scenario in the repo parses and passes the dry run, and the ledger
//! builds over the real pin and rule maps (docs/hld/16-scenarios.md). Bazel
//! declares the inputs as data; Cargo finds them from CARGO_MANIFEST_DIR.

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
