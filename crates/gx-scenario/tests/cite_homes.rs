//! Cited ids and the mechanism their killing mutation breaks (fx9-cr-ids): a scenario that cites an id of [`GROUPS`] proves it
//! only through a mutation that lists it and makes the scenario fail
//! (`run::prove`), so the id's rule-map row (the `Home` column of
//! `docs/rules`) must name what that mutation breaks. A mutation does not
//! say what it breaks, so its group file declares that beside its `ALL`
//! rows (`HOMES`, read as [`Mutation::homes`]): the module the row's
//! `Home` cell names, or its `Mechanism` where the cell names none. A
//! mutation that lists an id of [`GROUPS`] and declares no home fails the
//! test until it does. See docs/hld/16-scenarios.md, "Word groups".
//!
//! The defect this guards: the attached-bonus mutation listed 301.5c and
//! 303.4e, whose rows are an Equipment creature's attach check and the
//! Aura controller's store column, while the mutation breaks the
//! attached-to filter atom (301.5f, 303.4m).

gx_alloc::install!();

use gx_scenario::dsl;
use gx_scenario::ledger::{self, Home};
use gx_scenario::run::engine::Mutation;
use gx_scenario::run::{self, CoreEngine, Outcome, RunResult};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The CR sections whose cited ids are checked, wherever the scenario lives.
const GROUPS: &[&str] = &["301", "303"];

/// Each mutation's declared homes, by its bare name.
type Declared = BTreeMap<String, Vec<&'static str>>;

fn declared_homes() -> Declared {
    let mut out: Declared = BTreeMap::new();
    for (m, h) in Mutation::homes() {
        out.entry(m.to_string()).or_default().push(h);
    }
    out
}

/// Whether `id` is in a section of [`GROUPS`] (`301.5f`, not `3010`).
fn in_groups(id: &str) -> bool {
    GROUPS.iter().any(|g| {
        id.strip_prefix(g)
            .is_some_and(|r| r.is_empty() || r.starts_with('.'))
    })
}

/// What a rule-map row homes an id at: its module, else its mechanism.
fn row_home(h: &Home) -> String {
    h.module().unwrap_or_else(|| h.mechanism.clone())
}

fn root() -> PathBuf {
    ledger::root().expect("repo root with tools/spike/cr-ids.txt")
}

/// The problems with one cited id: `killers` are the mutations that list
/// it and make its scenario fail.
fn check_cite(
    id: &str,
    home: Option<&Home>,
    killers: &[String],
    declared: &Declared,
) -> Vec<String> {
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
        match declared.get(m) {
            None => out.push(format!("{id}: killed by {m}, which declares no home")),
            Some(hs) if !hs.iter().any(|h| *h == row_home(home)) => out.push(format!(
                "{id}: its row ({}) homes it at {}, but {m} breaks {}",
                home.at,
                row_home(home),
                hs.join(", ")
            )),
            Some(_) => {}
        }
    }
    out
}

/// Runs one passing scenario on every mutation listing one of its cites;
/// returns its cites, each with the mutations that kill it.
fn killers(
    root: &Path,
    file: &Path,
    pin: &ledger::Pin,
    good: &RunResult,
    pairs: &mut usize,
) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> =
        good.cites.iter().map(|c| (c.clone(), Vec::new())).collect();
    let stem = Path::new(&good.path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&good.name);
    for (m, ids) in Mutation::all() {
        if !out.iter().any(|(c, _)| ids.contains(&c.as_str())) {
            continue;
        }
        *pairs += 1;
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
    for (m, ids, stems) in Mutation::scoped() {
        if !stems.contains(&stem) || !out.iter().any(|(c, _)| ids.contains(&c.as_str())) {
            continue;
        }
        *pairs += 1;
        let (_, why) = run::run_file_traced(root, file, pin, &mut CoreEngine::mutant(m));
        if why != Some(run::Failure::Expectation) {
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
    let declared = declared_homes();
    let mut problems = Vec::new();
    // Each declared mutation's ids of [`GROUPS`], and whether a scenario it
    // kills cites them; a mutation naming one without a home is a problem.
    let mut listed: BTreeMap<String, bool> = BTreeMap::new();
    for (m, ids) in Mutation::all().chain(Mutation::scoped().map(|(m, ids, _)| (m, ids))) {
        for id in ids.iter().filter(|i| in_groups(i)) {
            if declared.contains_key(&m.to_string()) {
                listed.insert(format!("{m} {id}"), false);
            } else {
                problems.push(format!("{m} lists {id} and declares no home (`HOMES`)"));
            }
        }
    }
    let (mut seen, mut pairs) = (0, 0);
    for file in run::files(&root) {
        // A run's cites are the parsed file's: a scenario that cites no id of [`GROUPS`] needs no run.
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        if !dsl::parse(&text).is_ok_and(|sc| sc.cited().into_iter().any(in_groups)) {
            continue;
        }
        let rel = file.strip_prefix(&root).unwrap_or(&file).to_string_lossy();
        let good = run::run_file(&root, &file, &inputs.pin, &mut CoreEngine::new());
        match good.outcome {
            Outcome::Pass => {}
            Outcome::NotImpl(_) => continue,
            ref o => {
                problems.push(format!("{rel}: {o:?}"));
                continue;
            }
        }
        seen += 1;
        for (id, ks) in killers(&root, &file, &inputs.pin, &good, &mut pairs) {
            if !inputs.pin.has(&id) {
                problems.push(format!("{rel}: {id} is not in cr-ids.txt"));
            }
            for p in check_cite(&id, inputs.homes.get(&id), &ks, &declared) {
                problems.push(format!("{rel}: {p}"));
            }
            for k in &ks {
                if let Some(v) = listed.get_mut(&format!("{k} {id}")) {
                    *v = true;
                }
            }
        }
    }
    println!("cite_homes: {seen} scenarios, {pairs} pairs, {} listed", listed.len());
    assert!(seen >= 3, "found {seen} scenarios citing {GROUPS:?}");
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
    let declared = declared_homes();
    for id in ["301.5c", "303.4e"] {
        let p = check_cite(id, inputs.homes.get(id), &ks, &declared);
        assert_eq!(p.len(), 1, "{id}: {p:?}");
    }
    for id in ["301.5f", "303.4m"] {
        let p = check_cite(id, inputs.homes.get(id), &ks, &declared);
        assert!(p.is_empty(), "{id}: {p:?}");
    }
    // A mutation with no declared home is refused, and a section is not a prefix.
    let p = check_cite(
        "301.5f",
        inputs.homes.get("301.5f"),
        &["NoHaste".to_string()],
        &declared,
    );
    assert_eq!(p.len(), 1, "{p:?}");
    assert!(in_groups("303.4m") && in_groups("301") && !in_groups("3010") && !in_groups("608.3c"));
}
