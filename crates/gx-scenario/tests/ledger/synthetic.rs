//! Tests for `gx_scenario::ledger::synthetic`.

use gx_scenario::dsl;
use gx_scenario::ledger::synthetic::{self, Summary};
use gx_scenario::ledger::{self, Pin};

const PIN: &str = "# ids\n119.1\n702.9a\n702.9b\n702.19b\n";

fn scn(name: &str, cites: &str, def_line: &str) -> dsl::Scenario {
    let text = format!(
        "scenario {name}\ncites {cites}\nsource cr-rule 119.1\nseats 2\n{def_line}[setup]\nturn p1 main1\n[expect]\nlife p1 20\n"
    );
    dsl::parse(&text).expect("fixture parses")
}

#[test]
fn analyze_separates_oracle_synthetic_def_and_no_def_scenarios() {
    let pin = Pin::parse(PIN);
    let real = scn(
        "real-trample",
        "702.19b",
        "def \"Runner\" oracle 00000000-0000-0000-0000-000000000001\n",
    );
    let synth_t = scn("synth-trample", "702.19b", "def \"Runner\" creature 3/3\n");
    let synth_f = scn("synth-flying", "702.9b 702.9a", "def \"Glider\" creature 2/2\n");
    let no_def = scn("start-life", "119.1", "");

    assert!(real.uses_oracle() && !synth_t.uses_oracle() && !no_def.uses_oracle());
    let rep = synthetic::analyze(
        &pin,
        &[
            ("scenarios/702/real-trample.scn", &real),
            ("scenarios/702/synth-trample.scn", &synth_t),
            ("scenarios/702/synth-flying.scn", &synth_f),
            ("scenarios/119/start-life.scn", &no_def),
        ],
    );
    assert_eq!(
        rep.summary,
        Summary {
            total_scenarios: 4,
            oracle_scenarios: 1,
            synthetic_def_scenarios: 2,
            no_def_scenarios: 1,
            cited_ids: 4,
            oracle_ids: 1,
            synthetic_only_ids: 3,
        }
    );
    let rows: Vec<(&str, usize, usize)> = rep
        .ids
        .iter()
        .map(|r| (r.id.as_str(), r.synthetic, r.no_def))
        .collect();
    assert_eq!(rows, vec![("119.1", 1, 1), ("702.9a", 1, 0), ("702.9b", 1, 0)]);
    let tsv = synthetic::tsv(&rep);
    let lines: Vec<&str> = tsv.lines().collect();
    assert_eq!(
        lines,
        vec![
            synthetic::TSV_HEADER,
            "119.1\t1\t1\tscenarios/119/start-life.scn",
            "702.9a\t1\t0\tscenarios/702/synth-flying.scn",
            "702.9b\t1\t0\tscenarios/702/synth-flying.scn",
        ]
    );
    assert_eq!(
        synthetic::summary_line(&rep.summary),
        "synthetic-ids: 1/4 scenarios use oracle defs (2 synthetic-def, 1 no-def); 3/4 cited CR ids are synthetic-only"
    );
}

#[test]
fn corpus_scan_reports_synthetic_only_ids_consistently() {
    let root = ledger::root().expect("repo root");
    let pin = ledger::inputs(&root).expect("ledger inputs").pin;
    let rep = synthetic::scan(&root, &pin).expect("scan corpus");
    let s = rep.summary;
    assert_eq!(
        s.total_scenarios,
        s.oracle_scenarios + s.synthetic_def_scenarios + s.no_def_scenarios
    );
    assert_eq!(s.cited_ids, s.oracle_ids + s.synthetic_only_ids);
    assert_eq!(rep.ids.len(), s.synthetic_only_ids);
    assert!(s.oracle_scenarios > 0 && s.synthetic_only_ids > 0);
}
