//! Edge-mutant and real-Oracle-definition coverage for CR 302.6 and CR 400.3
//! (issue #3481, PR 1).
//!
//! Each id has a second passing scenario backed by real Oracle definitions
//! (`def "..." oracle <id>`) and a scoped edge mutant whose name is not a
//! whole-rule switch-off (`!run::switch_off`), killing the scenario on an
//! `[expect]` fact past an earlier check that the rule itself is still active.

gx_alloc::install!();

use gx_scenario::run::engine::Mutation;
use gx_scenario::{dsl, ledger, run};
use std::path::Path;

fn has_real_oracle_def(root: &Path, rel: &str) -> bool {
    let text = std::fs::read_to_string(root.join(rel)).expect("scenario readable");
    let sc = dsl::parse(&text).expect("scenario parses");
    sc.defs.iter().any(|d| d.item.oracle.is_some())
}

fn first_fail_line(outcome: &run::Outcome) -> u32 {
    match outcome {
        run::Outcome::Fail(ps) => ps.first().map_or(0, |p| p.line),
        other => panic!("expected Fail, got {other:?}"),
    }
}

#[test]
fn cr_302_6_has_a_real_oracle_scenario_and_clears_switch_off_only() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let raw: Vec<run::RunResult> = run::files(&root)
        .into_iter()
        .filter(|p| p.starts_with(root.join("scenarios/302")))
        .map(|p| run::run_file(&root, &p, &inputs.pin, &mut run::CoreEngine::new()))
        .filter(|r| r.cites.iter().any(|c| c == "302.6"))
        .collect();
    let proved = run::prove(&root, &inputs.pin, raw.clone());
    let rows = ledger::derive_with(
        &inputs.pin,
        &inputs.homes,
        &inputs.multi,
        &inputs.unobservable,
        &proved,
    );
    let row = rows
        .iter()
        .find(|r| r.id == "302.6")
        .expect("302.6 ledger row");
    assert_eq!(row.status, ledger::Status::Follows, "302.6 follows");
    assert!(
        row.weak != Some(run::Credit::SwitchOff),
        "CR 302.6 is still switch-off only in the ledger (credit = {:?})",
        row.credit()
    );
    let real: Vec<&run::RunResult> = raw
        .iter()
        .filter(|r| r.outcome == run::Outcome::Pass && has_real_oracle_def(&root, &r.path))
        .collect();
    assert!(
        !real.is_empty(),
        "CR 302.6 has no passing scenario with a real Oracle definition in scenarios/302/"
    );
    let m = Mutation::by_name("OpponentTurnClearsSickness")
        .expect("edge mutant OpponentTurnClearsSickness registered");
    assert!(
        !run::switch_off("OpponentTurnClearsSickness"),
        "OpponentTurnClearsSickness must not be classified as switch-off"
    );
    // The folder also holds scenarios of other parts of the rule: one that this mutant kills.
    let run_as = |r: &run::RunResult, m| {
        let path = root.join(&r.path);
        run::run_file_traced(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m))
    };
    let killed = real
        .iter()
        .find(|r| run_as(r, m).1 == Some(run::Failure::Expectation))
        .unwrap_or(&real[0]);
    let path = root.join(&killed.path);
    let (bad, why) = run_as(killed, m);
    assert_eq!(
        why,
        Some(run::Failure::Expectation),
        "OpponentTurnClearsSickness must kill {} on an expectation: {:?}",
        killed.path,
        bad.outcome
    );
    let off = Mutation::by_name("SicknessIgnored").expect("SicknessIgnored");
    let (off_bad, off_why) =
        run::run_file_traced(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(off));
    assert_eq!(
        off_why,
        Some(run::Failure::Expectation),
        "SicknessIgnored must also kill {} on an expectation: {:?}",
        killed.path,
        off_bad.outcome
    );
    let edge_line = first_fail_line(&bad.outcome);
    let whole_line = first_fail_line(&off_bad.outcome);
    assert!(
        edge_line > whole_line,
        "edge mutant OpponentTurnClearsSickness (line {edge_line}) must pass the earlier \
         turn-1 sickness check that SicknessIgnored fails (line {whole_line})"
    );
}

#[test]
fn cr_400_3_has_a_second_real_oracle_scenario_and_edge_mutant() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let raw: Vec<run::RunResult> = run::files(&root)
        .into_iter()
        .filter(|p| p.starts_with(root.join("scenarios/400")))
        .map(|p| run::run_file(&root, &p, &inputs.pin, &mut run::CoreEngine::new()))
        .filter(|r| r.cites.first().map(String::as_str) == Some("400.3"))
        .collect();
    assert!(
        raw.len() >= 2,
        "CR 400.3 has only {} primary scenario(s) in scenarios/400/ (expected >= 2)",
        raw.len()
    );
    let real: Vec<&run::RunResult> = raw
        .iter()
        .filter(|r| r.outcome == run::Outcome::Pass && has_real_oracle_def(&root, &r.path))
        .collect();
    assert!(
        !real.is_empty(),
        "CR 400.3 has no passing primary scenario with a real Oracle definition in scenarios/400/"
    );
    let m = Mutation::by_name("BorrowedLibraryToController")
        .expect("edge mutant BorrowedLibraryToController registered");
    assert!(
        !run::switch_off("BorrowedLibraryToController"),
        "BorrowedLibraryToController must not be classified as switch-off"
    );
    let path = root.join(&real[0].path);
    let (bad, why) = run::run_file_traced(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
    assert_eq!(
        why,
        Some(run::Failure::Expectation),
        "BorrowedLibraryToController must kill {} on an expectation: {:?}",
        real[0].path,
        bad.outcome
    );
    let edge_line = first_fail_line(&bad.outcome);
    for whole in ["MoveToController", "DiesToControllersYard"] {
        let wm = Mutation::by_name(whole).unwrap_or_else(|| panic!("missing {whole}"));
        let (wb, ww) =
            run::run_file_traced(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(wm));
        assert_eq!(
            ww,
            Some(run::Failure::Expectation),
            "{whole} must also kill {} on an expectation: {:?}",
            real[0].path,
            wb.outcome
        );
        let whole_line = first_fail_line(&wb.outcome);
        assert!(
            edge_line > whole_line,
            "edge mutant BorrowedLibraryToController (line {edge_line}) must pass earlier \
             graveyard/hand checks that {whole} fails (line {whole_line})"
        );
    }
}
