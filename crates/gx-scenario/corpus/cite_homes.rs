//! Cited ids and the mechanism their killing mutation breaks (fx9-cr-ids,
//! REVIEW-337 F1): a scenario under `scenarios/301` or `scenarios/303`
//! proves a cited id only through a mutation that lists it and makes the
//! scenario fail (`run::prove`), so the id's rule-map row (the `Home`
//! column of `docs/rules`) must name what that mutation breaks. A mutation
//! does not say what it breaks, so [`BREAKS`] declares it here, read from
//! each mutation's hook; a mutation that kills one of these scenarios and
//! is not declared fails the test until it is.
//!
//! The defect this guards: the attached-bonus mutation listed 301.5c and
//! 303.4e, whose rows are an Equipment creature's attach check and the
//! Aura controller's store column, while the mutation breaks the
//! attached-to filter atom (301.5f, 303.4m). See docs/hld/16-scenarios.md.

gx_alloc::install!();

use gx_scenario::ledger::{self, Home};
use gx_scenario::run::engine::Mutation;
use gx_scenario::run::{self, CoreEngine, Outcome};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Each mutation that kills a 301 or 303 scenario, with the `Home` cells
/// (verbatim, from `docs/rules`) of the mechanism its hook breaks.
const BREAKS: &[(&str, &[&str])] = &[
    // program/statics.rs: `Scope::Attached` compiles as the source itself.
    (
        "AttachedBonusOnSource",
        &["`gx-compile::filter` atom attached-to"],
    ),
    // program.rs: the Aura spell's enchant target slot is dropped.
    (
        "AuraUntargeted",
        &["`gx-compile::keyword` enchant row: target slot"],
    ),
    // mutant/attach.rs: the Aura spell's `Attach` is undone as it enters.
    (
        "AuraEntersUnattached",
        &["`ZoneMove` plus `Attach` in one event batch"],
    ),
];

/// The groups whose scenarios this test reads.
const GROUPS: &[&str] = &["301", "303"];

fn root() -> PathBuf {
    ledger::root().expect("repo root with tools/spike/cr-ids.txt")
}

/// The problems with one cited id: `killers` are the mutations that list
/// it and make its scenario fail.
fn check_cite(id: &str, home: Option<&Home>, killers: &[String]) -> Vec<String> {
    let Some(home) = home else {
        return vec![format!("{id}: no rule-map row in docs/rules")];
    };
    if killers.is_empty() {
        return vec![format!(
            "{id}: no mutation that lists it kills the scenario"
        )];
    }
    let mut out = Vec::new();
    for m in killers {
        match BREAKS.iter().find(|(n, _)| n == m) {
            None => out.push(format!("{id}: killed by {m}, not declared in BREAKS")),
            Some((_, homes)) if !homes.contains(&home.home.as_str()) => out.push(format!(
                "{id}: its row ({}) homes it at {}, but {m} breaks {homes:?}",
                home.at, home.home
            )),
            Some(_) => {}
        }
    }
    out
}

/// Runs one scenario on every mutation listing one of its cites; returns
/// its cites, each with the mutations that kill it.
fn killers(root: &Path, file: &Path, pin: &ledger::Pin) -> Vec<(String, Vec<String>)> {
    let good = run::run_file(root, file, pin, &mut CoreEngine::new());
    assert_eq!(
        good.outcome,
        Outcome::Pass,
        "{}: {:?}",
        good.path,
        good.outcome
    );
    let mut out: Vec<(String, Vec<String>)> =
        good.cites.iter().map(|c| (c.clone(), Vec::new())).collect();
    for (m, ids) in Mutation::all() {
        if !out.iter().any(|(c, _)| ids.contains(&c.as_str())) {
            continue;
        }
        let bad = run::run_file(root, file, pin, &mut CoreEngine::mutant(m));
        if !matches!(bad.outcome, Outcome::Fail(_)) {
            continue;
        }
        for (c, ks) in &mut out {
            if ids.contains(&c.as_str()) {
                ks.push(m.to_string());
            }
        }
    }
    out
}

#[test]
fn cited_ids_are_homed_where_their_killing_mutation_breaks() {
    let root = root();
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let mut problems = Vec::new();
    // Ids each declared mutation lists in the 300-310 range, and whether a
    // scenario it kills cites them.
    let mut listed: BTreeMap<String, bool> = BTreeMap::new();
    for (m, ids) in Mutation::all() {
        if BREAKS.iter().any(|(n, _)| *n == m.to_string()) {
            for id in ids
                .iter()
                .filter(|i| GROUPS.iter().any(|g| i.starts_with(g)))
            {
                listed.insert(format!("{m} {id}"), false);
            }
        }
    }
    let mut seen = 0;
    for file in run::files(&root) {
        let rel = file.strip_prefix(&root).unwrap_or(&file).to_string_lossy();
        if !GROUPS
            .iter()
            .any(|g| rel.starts_with(&format!("scenarios/{g}/")))
        {
            continue;
        }
        seen += 1;
        for (id, ks) in killers(&root, &file, &inputs.pin) {
            if !inputs.pin.has(&id) {
                problems.push(format!("{rel}: {id} is not in cr-ids.txt"));
            }
            for p in check_cite(&id, inputs.homes.get(&id), &ks) {
                problems.push(format!("{rel}: {p}"));
            }
            for k in &ks {
                if let Some(v) = listed.get_mut(&format!("{k} {id}")) {
                    *v = true;
                }
            }
        }
    }
    assert!(seen >= 3, "found {seen} scenarios under {GROUPS:?}");
    for (pair, cited) in &listed {
        if !cited {
            problems.push(format!("{pair}: no scenario it kills cites the id"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The old pairing fails the check: 301.5c and 303.4e are not homed at
/// the attached-to filter the mutation breaks.
#[test]
fn the_old_ids_are_rejected() {
    let inputs = ledger::inputs(&root()).expect("ledger inputs");
    let ks = vec!["AttachedBonusOnSource".to_string()];
    for id in ["301.5c", "303.4e"] {
        let p = check_cite(id, inputs.homes.get(id), &ks);
        assert_eq!(p.len(), 1, "{id}: {p:?}");
    }
    for id in ["301.5f", "303.4m"] {
        let p = check_cite(id, inputs.homes.get(id), &ks);
        assert!(p.is_empty(), "{id}: {p:?}");
    }
}
