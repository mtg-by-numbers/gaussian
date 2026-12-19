//! One id per kill and switch-off only (docs/hld/16-scenarios.md, Ledger
//! derivation; #3480, #3481).

use gx_scenario::ledger::{self, Multiplayer, Pin, Status};
use gx_scenario::run::{self, Outcome, RunResult};

const PIN: &str = "# ids\n119\n119.3\n119.5\n400\n400.7\n400.7b\n400.7c\n";

fn result(path: &str, cites: &[&str], seats: u8, outcome: Outcome) -> RunResult {
    RunResult {
        path: path.into(),
        name: path.into(),
        cites: cites.iter().map(|c| c.to_string()).collect(),
        seats,
        outcome,
        credit: run::Credit::Own,
    }
}

/// 16 "One id per kill": a kill by a row naming several cited ids credits
/// only the first of them the scenario cites; the others read `partial
/// (shared mutant)` until a kill of their own credits them. A row naming one
/// cited id credits it as before.
#[test]
fn a_shared_row_credits_one_id_per_kill() {
    use run::{Credit, Failure};
    let pin = Pin::parse(PIN);
    let raw = vec![
        result("scenarios/119/a.scn", &["119.5", "119.3"], 2, Outcome::Pass),
        result(
            "scenarios/400/b.scn",
            &["400.7b", "400.7c"],
            2,
            Outcome::Pass,
        ),
    ];
    let mutants: [(&str, &[&str]); 3] = [
        ("LifeWrong", &["119.3", "119.5"]),
        ("CarryWrong", &["400.7b", "400.7c"]),
        ("CarryCWrong", &["400.7c"]),
    ];
    let proved = run::prove_by(raw, &mutants, &[], |_, _| Some(Failure::Expectation));
    let credit = |id: &str| {
        proved
            .iter()
            .find(|r| r.cites.iter().any(|c| c == id))
            .map(|r| (r.outcome.word(), r.credit))
    };
    // The scenario's first cite takes the shared row's kill, whatever the row's order.
    assert_eq!(credit("119.5"), Some(("pass", Credit::Own)));
    assert_eq!(credit("119.3"), Some(("dry", Credit::Shared)));
    // A kill of its own lifts the shared id to an own proof.
    assert_eq!(credit("400.7b"), Some(("pass", Credit::Own)));
    assert_eq!(credit("400.7c"), Some(("pass", Credit::Own)));

    let rows = ledger::derive(
        &pin,
        &std::collections::BTreeMap::new(),
        &Multiplayer::default(),
        &proved,
    );
    let row = |id: &str| rows.iter().find(|r| r.id == id).expect("row");
    assert_eq!(row("119.5").status, Status::Follows);
    assert_eq!(row("119.3").status, Status::Partial);
    assert_eq!(row("119.3").credit(), Some("shared mutant"));
    assert_eq!(
        (row("119.3").pass, row("119.3").dry, row("119.3").shared),
        (0, 0, 1)
    );
    assert!(ledger::tsv(&rows).contains("\tscenarios/119/a.scn\tshared mutant\n"));
    assert!(ledger::summary(&rows).ends_with("follows edge 3, fixture only 0, switch-off or shared kill 0; partial shared mutant 1"));
}

/// 16 "Switch-off only": an id every proof of which is a switch-off mutant
/// still follows, and the report says so; one edge kill clears the mark.
#[test]
fn switch_off_only_ids_still_follow_and_are_marked() {
    use run::{Credit, Failure};
    for (name, off) in [
        ("NoHaste", true),
        ("NeverUntaps", true),
        ("SkipCleanup", true),
        ("ShuffleIgnored", true),
        ("UpkeepSkipped", true),
        ("LegendRuleOff", true),
        ("Nothing", false),
        ("TripleAsDouble", false),
        ("FightZeroPowerDeals", false),
    ] {
        assert_eq!(run::switch_off(name), off, "{name}");
    }
    let pin = Pin::parse(PIN);
    let raw = vec![
        result("scenarios/119/a.scn", &["119.3"], 2, Outcome::Pass),
        result("scenarios/119/b.scn", &["119.5"], 2, Outcome::Pass),
        result("scenarios/119/c.scn", &["119.5"], 2, Outcome::Pass),
    ];
    let mutants: [(&str, &[&str]); 3] = [
        ("GainIgnored", &["119.3"]),
        ("NoLifeSet", &["119.5"]),
        ("SetToHalf", &["119.5"]),
    ];
    let proved = run::prove_by(raw, &mutants, &[], |m, r| {
        (m != "SetToHalf" || r.path.ends_with("c.scn")).then_some(Failure::Expectation)
    });
    let a = proved
        .iter()
        .find(|r| r.path.ends_with("a.scn"))
        .expect("a");
    assert_eq!((a.outcome.word(), a.credit), ("pass", Credit::SwitchOff));
    let rows = ledger::derive(
        &pin,
        &std::collections::BTreeMap::new(),
        &Multiplayer::default(),
        &proved,
    );
    let row = |id: &str| rows.iter().find(|r| r.id == id).expect("row");
    assert_eq!(row("119.3").status, Status::Follows);
    assert_eq!(row("119.3").credit(), Some("switch-off only"));
    // b.scn is switch-off only, but c.scn has an edge kill: 119.5 is not marked.
    assert_eq!(row("119.5").status, Status::Follows);
    assert_eq!(row("119.5").credit(), None);
    assert!(ledger::summary(&rows).contains("follows edge 1, fixture only 0, switch-off or shared kill 1;"));
}
