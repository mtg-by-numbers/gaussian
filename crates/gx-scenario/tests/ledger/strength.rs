//! Follows by strength (docs/hld/16-scenarios.md): the three grades of a
//! `follows` row, the fixture-only ratchet and one kill, one id (T2).

use gx_scenario::ledger::{self, Multiplayer, Pin, Status, strength};
use gx_scenario::run::{self, Credit, Failure, Outcome, RunResult};
use std::collections::{BTreeMap, BTreeSet};

const PIN: &str = "# ids\n119\n119.3\n119.5\n119.7\n119.9\n";

fn pass(path: &str, cites: &[&str]) -> RunResult {
    RunResult {
        path: path.into(),
        name: path.into(),
        cites: cites.iter().map(|c| c.to_string()).collect(),
        seats: 2,
        outcome: Outcome::Pass,
        credit: Credit::Own,
    }
}

/// Wrong engines `Fix*` have no production site; the rest do.
fn graded(raw: Vec<RunResult>, mutants: &[(&'static str, &[&str])]) -> Vec<ledger::Row> {
    let proved = run::prove_graded(
        raw,
        mutants,
        &[],
        |m| !m.starts_with("Fix"),
        |_, _| Some(Failure::Expectation),
    );
    ledger::derive(
        &Pin::parse(PIN),
        &BTreeMap::new(),
        &Multiplayer::default(),
        &proved,
    )
}

/// An edge kill, a fixture-only kill, a switch-off kill and a kill shared
/// through two rows are four different grades of one status.
#[test]
fn follows_is_graded_edge_fixture_and_weak() {
    let raw = vec![
        pass("scenarios/119/a.scn", &["119.3"]),
        pass("scenarios/119/b.scn", &["119.5"]),
        pass("scenarios/119/c.scn", &["119.7"]),
        pass("scenarios/119/d.scn", &["119.9", "119"]),
    ];
    let mutants: [(&str, &[&str]); 6] = [
        ("LifeHalved", &["119.3"]),
        ("FixLifeHalved", &["119.5"]),
        ("NoLifeSet", &["119.7"]),
        // One wrong engine in two rows credits two ids of scenario d.
        ("PoolLost", &["119.9"]),
        ("PoolLost", &["119"]),
        ("FixPoolLost", &["119"]),
    ];
    let rows = graded(raw, &mutants);
    let row = |id: &str| rows.iter().find(|r| r.id == id).expect("row");
    assert!(rows.iter().filter(|r| r.id.starts_with("119")).all(|r| r.status == Status::Follows));
    assert_eq!(row("119.3").credit(), None);
    assert_eq!(row("119.5").credit(), Some("fixture only"));
    assert_eq!(row("119.7").credit(), Some("switch-off only"));
    assert_eq!(row("119.9").credit(), Some("shared kill"));
    assert_eq!(row("119").credit(), Some("shared kill"));
    assert_eq!(strength::grades(&rows), (1, 1, 3));
    assert!(ledger::summary(&rows).contains("follows edge 1, fixture only 1, switch-off or shared kill 3;"));
}

/// 16 "Follows by strength": a second scenario with an edge kill clears the mark.
#[test]
fn an_edge_kill_in_another_scenario_clears_fixture_only() {
    let raw = vec![
        pass("scenarios/119/a.scn", &["119.5"]),
        pass("scenarios/119/b.scn", &["119.5"]),
    ];
    let proved = run::prove_graded(
        raw,
        &[("FixHalved", &["119.5"][..]), ("Halved", &["119.5"][..])],
        &[],
        |m| !m.starts_with("Fix"),
        |m, r| (m == "FixHalved" || r.path.ends_with("b.scn")).then_some(Failure::Expectation),
    );
    let rows = ledger::derive(&Pin::parse(PIN), &BTreeMap::new(), &Multiplayer::default(), &proved);
    let r = rows.iter().find(|r| r.id == "119.5").expect("row");
    assert_eq!((r.status, r.credit()), (Status::Follows, None));
}

/// The ratchet: a new fixture-only `follows` row and a stale listing both fail.
#[test]
fn a_new_fixture_only_follows_row_is_refused() {
    let rows = graded(
        vec![pass("scenarios/119/b.scn", &["119.5"]), pass("scenarios/119/a.scn", &["119.3"])],
        &[("FixLifeHalved", &["119.5"]), ("LifeHalved", &["119.3"])],
    );
    let set = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<BTreeSet<_>>();
    assert!(strength::fixture_problems(&rows, &set(&["119.5"])).is_empty());
    let new = strength::fixture_problems(&rows, &set(&[]));
    assert_eq!(new.len(), 1);
    assert!(new[0].contains("119.5") && new[0].contains("fixture-only"), "{new:?}");
    let stale = strength::fixture_problems(&rows, &set(&["119.5", "119.3"]));
    assert_eq!(stale.len(), 1);
    assert!(stale[0].contains("119.3") && stale[0].contains("stale, remove me"), "{stale:?}");
}

#[test]
fn rows_naming_one_wrong_engine_twice_are_found() {
    let row = |n: &str, s: &[&str]| (n.to_string(), s.iter().map(|x| x.to_string()).collect::<Vec<_>>());
    let found = strength::shared(&[
        row("A", &["x", "y"]),
        row("A", &["y", "z"]),
        row("B", &["x"]),
        row("D", &["x"]),
    ]);
    let want: BTreeSet<(String, String)> = [("A", "y")]
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
    assert_eq!(found, want);
}

/// T2: `one kill credits one id` through every row. Two rows that name the same
/// wrong engine for the same scenario let one kill credit two ids, so the pairs
/// that do are listed in `scenarios/shared_kills.txt`, and a new one fails.
#[test]
fn one_wrong_engine_and_scenario_credit_one_id() {
    let root = ledger::root().expect("repo root");
    let (listed, mut problems) = strength::read_shared(&root);
    problems.extend(strength::shared_problems(&strength::shared_registered(), &listed));
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}
