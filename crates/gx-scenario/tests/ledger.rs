//! Ledger derivation, the report and tickets, over inline inputs
//! (docs/hld/16-scenarios.md, LLD, Algorithms).

gx_alloc::install!();

use gx_scenario::dsl::Problem;
use gx_scenario::ledger::{self, Multiplayer, Pin, Status};
use gx_scenario::run::{self, DryEngine, Outcome, RunResult};

const PIN: &str =
    "# ids\n101\n101.4\n119\n119.1\n119.1a\n119.3\n119.5\n400\n400.7\n400.7a\n400.7b\n400.7c\n";

const DOC: &str = "\
# A rules doc

| CR | Subject | Home | Mechanism | gorge |
|---|---|---|---|---|
| 101 | Group title | none | `definition` | none |
| 101.4 | APNAP | `gx-core::control::choose` order | `decision` | follows |
| 119, 119.1 | Life | `gx-core::control::game` start | `table` | follows |
| 119.1a | Team life | `gx-core::control::game`; plan: 15 | `deferred` | follows |
| 119.3 | Gain and lose | `gx-state::event` `GainLife` | `event` | follows |
| 119.5 | Set life | `gx-core::exec` `SET_LIFE` | `op` | follows |
| 400 | Group title | none | `definition` | none |
| 400.7 | New object | `gx-state::store` incarnation | `table` | partial |
| 400.7a-c | Carry | `gx-state::zone` carry table | `event` | unknown |
";

fn result(path: &str, cites: &[&str], seats: u8, outcome: Outcome) -> RunResult {
    RunResult {
        path: path.into(),
        name: path.into(),
        cites: cites.iter().map(|c| c.to_string()).collect(),
        seats,
        outcome,
    }
}

fn fail() -> Outcome {
    Outcome::Fail(vec![Problem {
        line: 3,
        msg: "differs".into(),
    }])
}

#[test]
fn rule_maps_home_ranges_and_lists() {
    let pin = Pin::parse(PIN);
    assert_eq!(pin.ids().len(), 12);
    let (homes, problems) = ledger::rule_maps("docs/rules/x.md", DOC, &pin);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(homes.len(), 12);
    assert_eq!(homes["400.7b"].mechanism, "event");
    assert_eq!(homes["119.1"].at, "docs/rules/x.md:7");
    assert_eq!(homes["119.5"].module().as_deref(), Some("gx-core::exec"));
    assert_eq!(
        homes["101.4"].module().as_deref(),
        Some("gx-core::control::choose")
    );
    assert_eq!(homes["101"].module(), None);
}

#[test]
fn rule_map_problems_are_reported() {
    let pin = Pin::parse(PIN);
    let doc = "| CR | Subject | Home | Mechanism |\n|---|---|---|---|\n| 119.5 | a | `gx-core::exec` | `op` |\n| 119.5 | b | `gx-core::exec` | `op` |\n| 999.9 | c | none | `op` |\n";
    let (_, problems) = ledger::rule_maps("d.md", doc, &pin);
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert!(problems[0].contains("already homed"));
    assert!(problems[1].contains("999.9"));
}

#[test]
fn statuses_follow_the_derivation() {
    let pin = Pin::parse(PIN);
    let (homes, _) = ledger::rule_maps("docs/rules/x.md", DOC, &pin);
    let multi = Multiplayer::parse("101.4\n# groups\n800\n");
    assert!(multi.covers("101.4") && multi.covers("800.4a") && !multi.covers("119.5"));
    let results = vec![
        result("scenarios/119/a.scn", &["119.5", "119.3"], 2, Outcome::Pass),
        result("scenarios/119/b.scn", &["119.3"], 2, fail()),
        result("scenarios/101/c.scn", &["101.4"], 2, Outcome::Pass),
        result("scenarios/400/d.scn", &["400.7"], 2, Outcome::Dry),
        result("scenarios/400/e.scn", &["400.7a"], 4, Outcome::Pass),
        result("scenarios/400/f.scn", &["400.7b"], 2, fail()),
    ];
    let rows = ledger::derive(&pin, &homes, &multi, &results);
    let st = |id: &str| rows.iter().find(|r| r.id == id).map(|r| r.status);
    assert_eq!(st("119.5"), Some(Status::Follows)); // passes, none fails
    assert_eq!(st("119.3"), Some(Status::Partial)); // one pass, one fail
    assert_eq!(st("101.4"), Some(Status::Partial)); // multiplayer, no four-seat pass
    assert_eq!(st("400.7"), Some(Status::NotImpl)); // dry proves nothing
    assert_eq!(st("400.7a"), Some(Status::Follows));
    assert_eq!(st("400.7b"), Some(Status::NotImpl)); // only failing
    assert_eq!(st("400.7c"), Some(Status::NotImpl));
    assert_eq!(st("119.1a"), Some(Status::Deferred));
    assert_eq!(st("101"), Some(Status::NA));
    assert_eq!(rows.len(), pin.ids().len());

    let tsv = ledger::tsv(&rows);
    let lines: Vec<&str> = tsv.lines().collect();
    assert_eq!(lines[0], ledger::TSV_HEADER);
    assert_eq!(lines.len(), 13);
    assert_eq!(
        lines[2],
        "101.4\tpartial\tgx-core::control::choose\tdecision\t1\t0\t0\tneeded\t-\tscenarios/101/c.scn"
    );
    assert_eq!(
        tsv,
        ledger::tsv(&ledger::derive(&pin, &homes, &multi, &results))
    );
    assert_eq!(
        ledger::summary(&rows),
        "ledger: 12 ids; follows 2, partial 2, not-impl 5, n/a 2, deferred 1"
    );
}

#[test]
fn tickets_come_from_one_template() {
    let pin = Pin::parse(PIN);
    let (homes, _) = ledger::rule_maps("docs/rules/x.md", DOC, &pin);
    let multi = Multiplayer::parse("101.4\n");
    let results = vec![
        result("scenarios/101/c.scn", &["101.4"], 2, Outcome::Pass),
        result("scenarios/119/a.scn", &["119.5"], 2, Outcome::Pass),
    ];
    let rows = ledger::derive(&pin, &homes, &multi, &results);
    let row = |id: &str| rows.iter().find(|r| r.id == id).expect("row");
    assert_eq!(ledger::ticket(row("119.5")), None);
    assert_eq!(ledger::ticket(row("101")), None);
    let t = ledger::ticket(row("101.4")).expect("a ticket");
    assert!(t.starts_with("title: CR 101.4: partial in gx-core::control::choose\n"));
    assert!(t.contains("labels: area/core, ledger/partial\n"));
    assert!(t.contains("Scenarios: scenarios/101/c.scn\n"));
    assert!(t.contains("a passing four-seat scenario cites it"));
    let t = ledger::ticket(row("400.7c")).expect("a ticket");
    assert!(t.contains("labels: area/state, ledger/not-impl\n"));
    assert!(t.contains("Scenarios: none yet: write one under scenarios/400/\n"));
}

#[test]
fn affected_scenarios_follow_homes() {
    let pin = Pin::parse(PIN);
    let (homes, _) = ledger::rule_maps("docs/rules/x.md", DOC, &pin);
    let results = vec![
        result("scenarios/119/a.scn", &["119.5"], 2, Outcome::Pass),
        result("scenarios/400/d.scn", &["400.7"], 2, Outcome::Dry),
        result("scenarios/101/c.scn", &["101.4"], 4, Outcome::Pass),
    ];
    let aff = |c: &[&str]| ledger::affected(&homes, &results, c);
    assert_eq!(
        aff(&["crates/gx-core/src/exec.rs"]),
        vec!["scenarios/119/a.scn"]
    );
    assert_eq!(
        aff(&["crates/gx-core/src/control/choose.rs"]),
        vec!["scenarios/101/c.scn"]
    );
    assert_eq!(
        aff(&["crates/gx-core/src/lib.rs"]),
        vec!["scenarios/101/c.scn", "scenarios/119/a.scn"]
    );
    assert_eq!(
        aff(&["crates/gx-state/src/store/mod.rs"]),
        vec!["scenarios/400/d.scn"]
    );
    assert_eq!(aff(&["docs/rules/x.md"]).len(), 3);
    assert_eq!(aff(&["scenarios/400/d.scn"]), vec!["scenarios/400/d.scn"]);
    assert!(aff(&["README.md"]).is_empty());
}

#[test]
fn dry_run_checks_ids_seats_and_handles() {
    let pin = Pin::parse(PIN);
    let ok = "scenario a\ncites 119.5\nsource cr-rule 119.5\nseats 2\n[setup]\ncard p1 battlefield \"Bear\" as @b\nturn p1 main1\n[actions]\np1 op MOVE @b graveyard\n[expect]\nstale @b\n";
    let sc = gx_scenario::dsl::parse(ok).expect("parses");
    assert_eq!(run::run(&sc, &pin, &mut DryEngine), Outcome::Dry);

    let bad = "scenario a\ncites 119.9\nsource cr-rule 119.5\nseats 2\n[setup]\ncard p1 battlefield \" Bear\" as @b\ncard p3 hand \"Bear\" as @b\nturn p1 main1\n[actions]\np1 op MOVE @c graveyard\n[expect]\nlife p4 3\n";
    let sc = gx_scenario::dsl::parse(bad).expect("parses");
    let Outcome::Invalid(ps) = run::run(&sc, &pin, &mut DryEngine) else {
        panic!("must be invalid");
    };
    let lines: Vec<u32> = ps.iter().map(|p| p.line).collect();
    assert_eq!(lines, vec![2, 6, 7, 7, 10, 12], "{ps:?}");
}
