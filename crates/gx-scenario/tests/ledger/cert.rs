//! Certification is its own column: a row with only cross-engine evidence is
//! not proven (docs/hld/16-scenarios.md, the certification slot).

use gx_scenario::ledger::{self, Cert, Multiplayer, Pin, Status};

#[test]
fn cert_b_alone_does_not_prove_a_rule() {
    let pin = Pin::parse("# ids\n119\n119.5\n");
    let (homes, _) = ledger::rule_maps(
        "docs/rules/x.md",
        "| CR | Subject | Home | Mechanism | gorge |\n|---|---|---|---|---|\n\
         | 119.5 | Set life | `gx-core::exec` `SET_LIFE` | `op` | follows |\n",
        &pin,
    );
    let mut rows = ledger::derive(&pin, &homes, &Multiplayer::parse(""), &[]);
    let row = rows.iter_mut().find(|r| r.id == "119.5").unwrap();
    row.cert = Some(Cert::B);
    assert_ne!(row.status, Status::Follows);
    let tsv = ledger::tsv(&rows);
    let line = tsv.lines().find(|l| l.starts_with("119.5\t")).unwrap();
    let cols: Vec<&str> = line.split('\t').collect();
    assert_eq!((cols[1], cols[8]), ("not-impl", "B"));
    assert!(!ledger::summary(&rows).contains("follows 1"));
}
