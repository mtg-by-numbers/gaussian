//! Tests for `gx-ledger --suggest-cites` and `--titles`: the pure logic over
//! fake results, a fake kill and hand-built rows.

use super::result;
use gx_scenario::ledger::suggest::{Suggestion, suggest_cites, titles};
use gx_scenario::ledger::{Pin, Row, Status};
use gx_scenario::run::{Failure, Outcome, RunResult};
use std::collections::BTreeSet;

fn wanted(ids: &[&str]) -> BTreeSet<String> {
    ids.iter().map(|s| (*s).to_string()).collect()
}

fn pass(path: &str, cites: &[&str]) -> RunResult {
    result(path, cites, 2, Outcome::Pass)
}

fn sug(s: &str, id: &str, m: &str) -> Suggestion {
    Suggestion {
        scenario: s.into(),
        id: id.into(),
        mutant: m.into(),
    }
}

#[test]
fn kill_on_uncited_wanted_id_is_suggested() {
    let ps = [pass("a.scn", &["1.1"])];
    let rows: [(&str, &[&str]); 1] = [("M", &["1.1", "2.2"])];
    let out = suggest_cites(&ps, &rows, &wanted(&["1.1", "2.2"]), |_, _| {
        Some(Failure::Expectation)
    });
    assert_eq!(out, vec![sug("a.scn", "2.2", "M")]);
}

#[test]
fn non_expectation_and_unwanted_and_survivors_are_not_suggested() {
    let ps = [pass("a.scn", &[])];
    let rows: [(&str, &[&str]); 3] = [("R", &["2.2"]), ("P", &["2.2"]), ("U", &["9.9"])];
    let out = suggest_cites(&ps, &rows, &wanted(&["2.2"]), |m, _| match m {
        "R" => Some(Failure::Refused),
        "P" => Some(Failure::Panic),
        _ => Some(Failure::Expectation),
    });
    assert!(out.is_empty(), "{out:?}");
    let none = suggest_cites(&ps, &rows, &wanted(&["2.2"]), |_, _| None);
    assert!(none.is_empty());
}

#[test]
fn only_passing_scenarios_are_tried() {
    let failing = result("f.scn", &[], 2, Outcome::Dry);
    let out = suggest_cites(
        &[failing],
        &[("M", &["2.2"][..])],
        &wanted(&["2.2"]),
        |_, _| Some(Failure::Expectation),
    );
    assert!(out.is_empty());
}

#[test]
fn output_is_sorted_and_deduplicated() {
    let ps = [pass("b.scn", &[]), pass("a.scn", &[])];
    let rows: [(&str, &[&str]); 2] = [("Z", &["2.2", "1.1"]), ("Z", &["1.1"])];
    let out = suggest_cites(&ps, &rows, &wanted(&["1.1", "2.2"]), |_, _| {
        Some(Failure::Expectation)
    });
    assert_eq!(
        out,
        vec![
            sug("a.scn", "1.1", "Z"),
            sug("a.scn", "2.2", "Z"),
            sug("b.scn", "1.1", "Z"),
            sug("b.scn", "2.2", "Z"),
        ]
    );
    assert_eq!(out[0].line(), "a.scn\t1.1\tZ");
}

fn row(id: &str, status: Status, scenarios: &[&str]) -> Row {
    Row {
        id: id.into(),
        status,
        home: None,
        pass: 0,
        fail: 0,
        dry: 0,
        shared: 0,
        switch_off: false,
        multi: false,
        four_seat: false,
        cert: None,
        scenarios: scenarios.iter().map(|s| (*s).to_string()).collect(),
    }
}

const PIN: &str =
    "# ids\n10.1\n10.1a\n10.1b\n20.1\n20.1a\n30.1\n30.1a\n40.1\n40.1a\n40.1b\n50.1\n50.1a\n";

#[test]
fn titles_list_uncited_titles_a_scenario_could_close() {
    let pin = Pin::parse(PIN);
    let rows = vec![
        row("10.1", Status::Partial, &[]),
        row("10.1a", Status::Follows, &["z.scn", "y.scn", "z.scn"]),
        row("10.1b", Status::NA, &[]),
        // a not-impl subrule keeps the title closed
        row("20.1", Status::Partial, &[]),
        row("20.1a", Status::NotImpl, &[]),
        // cited titles are not listed
        row("30.1", Status::Partial, &["c.scn"]),
        row("30.1a", Status::Follows, &["c.scn"]),
        // only n/a or deferred subrules: nothing follows
        row("40.1", Status::NA, &[]),
        row("40.1a", Status::NA, &[]),
        row("40.1b", Status::Deferred, &[]),
        // a title that already follows
        row("50.1", Status::Follows, &[]),
        row("50.1a", Status::Follows, &["x.scn"]),
    ];
    let got = titles(&pin, &rows);
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].id, "10.1");
    assert_eq!(got[0].subrules, vec!["10.1a".to_string()]);
    assert_eq!(
        got[0].scenarios,
        vec!["y.scn".to_string(), "z.scn".to_string()]
    );
    assert_eq!(got[0].line(), "10.1\t10.1a\ty.scn,z.scn");
}
