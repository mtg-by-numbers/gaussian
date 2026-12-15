//! Scenarios that state their situation by engine ops alone (#3482).
//!
//! A scenario whose actions are only `op` lines and passes proves the op, not
//! that a player can reach it. It must say why in an `engine-only "reason"`
//! header line, or be in `scenarios/engine-only.txt`, the frozen list of the
//! files that were that way when the check came in. The list only shrinks.

use std::collections::BTreeSet;
use std::path::Path;

use gx_scenario::{dsl, run};

/// Problems found over `(repo-relative path, parsed scenario)` pairs and the
/// frozen list's paths; empty when the corpus is clean.
fn problems(scns: &[(String, dsl::Scenario)], frozen: &BTreeSet<String>) -> Vec<String> {
    let mut out = Vec::new();
    let known: BTreeSet<&str> = scns.iter().map(|(p, _)| p.as_str()).collect();
    for f in frozen {
        if !known.contains(f.as_str()) {
            out.push(format!("{f}: in engine-only.txt but no such scenario"));
        }
    }
    for (path, s) in scns {
        let ops = s.only_ops_and_passes();
        let listed = frozen.contains(path);
        if ops && s.engine_only.is_none() && !listed {
            out.push(format!(
                "{path}: only op lines and passes; drive a cast or an activation, or add `engine-only \"reason\"`"
            ));
        }
        if listed && !ops {
            out.push(format!("{path}: stale in engine-only.txt (no longer only ops); remove it"));
        }
        if listed && s.engine_only.is_some() {
            out.push(format!("{path}: has a reason; remove it from engine-only.txt"));
        }
        if s.engine_only.is_some() && !ops {
            out.push(format!("{path}: engine-only on a scenario that drives players; remove the line"));
        }
    }
    out
}

fn frozen_list(root: &Path) -> BTreeSet<String> {
    let text = std::fs::read_to_string(root.join("scenarios/engine-only.txt"))
        .expect("scenarios/engine-only.txt");
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_string)
        .collect()
}

#[test]
fn only_op_scenarios_carry_a_reason_or_are_frozen() {
    let root = gx_scenario::ledger::root().expect("repo root");
    let scns: Vec<(String, dsl::Scenario)> = run::files(&root)
        .iter()
        .map(|p| {
            let rel = p.strip_prefix(&root).unwrap_or(p).to_string_lossy().into_owned();
            let text = std::fs::read_to_string(p).expect("read scenario");
            (rel, dsl::parse(&text).expect("parses"))
        })
        .collect();
    if std::env::var_os("GX_PRINT_ENGINE_ONLY").is_some() {
        for (p, s) in &scns {
            if s.only_ops_and_passes() && s.engine_only.is_none() {
                println!("{p}");
            }
        }
    }
    let p = problems(&scns, &frozen_list(&root));
    assert!(p.is_empty(), "engine-only check:\n{}", p.join("\n"));
}

fn scn(header: &str, body: &str) -> dsl::Scenario {
    let text = format!(
        "scenario t\ncites 603.2\nsource cr-rule 603.2\nseats 2\n{header}\n[setup]\nturn p1 main1\npriority p1\n\n[actions]\n{body}\n"
    );
    dsl::parse(&text).expect("parses")
}

#[test]
fn a_new_op_only_scenario_without_a_reason_fails() {
    let s = scn("", "p1 pass\np1 op DRAW p1");
    assert!(s.only_ops_and_passes());
    let p = problems(&[("scenarios/x/t.scn".into(), s)], &BTreeSet::new());
    assert_eq!(p.len(), 1, "{p:?}");
}

#[test]
fn a_reason_or_a_listing_passes_and_a_stale_listing_fails() {
    let with = scn("engine-only \"no card makes this event\"", "p1 op DRAW p1");
    assert!(problems(&[("a.scn".into(), with)], &BTreeSet::new()).is_empty());
    let bare = scn("", "p1 op DRAW p1");
    let listed: BTreeSet<String> = ["a.scn".to_string()].into();
    assert!(problems(&[("a.scn".into(), bare)], &listed).is_empty());
    let driven = scn("", "p1 op DRAW p1\np1 pass\np1 cast @c");
    assert!(!driven.only_ops_and_passes());
    assert_eq!(problems(&[("a.scn".into(), driven)], &listed).len(), 1);
    let gone: BTreeSet<String> = ["b.scn".to_string()].into();
    assert_eq!(problems(&[], &gone).len(), 1);
}

#[test]
fn the_reason_is_required_and_once() {
    let base = "scenario t\ncites 603.2\nsource cr-rule 603.2\nseats 2\n";
    assert!(dsl::parse(&format!("{base}engine-only\n[setup]\nturn p1 main1\n")).is_err());
    assert!(dsl::parse(&format!("{base}engine-only \"  \"\n[setup]\nturn p1 main1\n")).is_err());
    assert!(
        dsl::parse(&format!("{base}engine-only \"a\"\nengine-only \"b\"\n[setup]\nturn p1 main1\n"))
            .is_err()
    );
}
