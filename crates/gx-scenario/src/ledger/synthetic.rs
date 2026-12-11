//! `gx-scenario::ledger::synthetic`: CR ids whose every citing scenario is
//! synthetic (no `def "..." oracle ID`, so `gx-front`/`gx-compile` are off the proof path).

use super::Pin;
use crate::{dsl, run};
use std::collections::BTreeMap;
use std::path::Path;

/// Corpus-wide real-definition vs synthetic scenario counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub total_scenarios: usize,
    pub oracle_scenarios: usize,
    pub synthetic_def_scenarios: usize,
    pub no_def_scenarios: usize,
    pub cited_ids: usize,
    pub oracle_ids: usize,
    pub synthetic_only_ids: usize,
}

/// One CR id whose every citing scenario is synthetic (zero real-Oracle scenarios).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyntheticId {
    pub id: String,
    pub synthetic: usize,
    pub no_def: usize,
    pub scenarios: Vec<String>,
}

/// Result of scanning the corpus for synthetic-only CR ids.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub summary: Summary,
    pub ids: Vec<SyntheticId>,
}

pub const TSV_HEADER: &str = "cr\tsynthetic\tno_def\tscenarios";

/// Computes the synthetic-only CR id report over parsed scenarios.
pub fn analyze(pin: &Pin, scenarios: &[(&str, &dsl::Scenario)]) -> Report {
    let mut s = Summary {
        total_scenarios: scenarios.len(),
        ..Summary::default()
    };
    // Per cited id: (oracle_count, synthetic_count, no_def_count, synthetic_paths).
    let mut by_id: BTreeMap<&str, (usize, usize, usize, Vec<String>)> = BTreeMap::new();
    for &(path, sc) in scenarios {
        let (oracle, no_def) = (sc.uses_oracle(), sc.defs.is_empty());
        if oracle {
            s.oracle_scenarios += 1;
        } else if no_def {
            s.no_def_scenarios += 1;
        } else {
            s.synthetic_def_scenarios += 1;
        }
        for id in sc.cited() {
            let e = by_id.entry(id).or_default();
            if oracle {
                e.0 += 1;
            } else {
                e.1 += 1;
                e.2 += usize::from(no_def);
                e.3.push(path.to_string());
            }
        }
    }
    let mut ids = Vec::new();
    for id in pin.ids() {
        let Some((ora, syn, nd, paths)) = by_id.get_mut(id.as_str()) else {
            continue;
        };
        s.cited_ids += 1;
        if *ora > 0 {
            s.oracle_ids += 1;
        } else {
            s.synthetic_only_ids += 1;
            paths.sort();
            let scenarios = std::mem::take(paths);
            ids.push(SyntheticId {
                id: id.clone(),
                synthetic: *syn,
                no_def: *nd,
                scenarios,
            });
        }
    }
    Report { summary: s, ids }
}

/// Parses every scenario under `root/scenarios/` and builds the synthetic-only report.
pub fn scan(root: &Path, pin: &Pin) -> Result<Report, Vec<String>> {
    let (mut parsed, mut errors) = (Vec::new(), Vec::new());
    for path in run::files(root) {
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        match std::fs::read_to_string(&path).map(|t| dsl::parse(&t)) {
            Ok(Ok(sc)) => parsed.push((rel, sc)),
            Ok(Err(p)) => errors.push(format!("{rel}: {p}")),
            Err(e) => errors.push(format!("{rel}: {e}")),
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    let refs: Vec<(&str, &dsl::Scenario)> = parsed.iter().map(|(p, sc)| (p.as_str(), sc)).collect();
    Ok(analyze(pin, &refs))
}

/// Deterministic TSV (`TSV_HEADER`, then one line per synthetic-only CR id in CR order).
pub fn tsv(report: &Report) -> String {
    let mut out = format!("{TSV_HEADER}\n");
    for r in &report.ids {
        let paths = r.scenarios.join(",");
        out.push_str(&format!(
            "{}\t{}\t{}\t{paths}\n",
            r.id, r.synthetic, r.no_def
        ));
    }
    out
}

/// One-line summary of corpus real-definition coverage.
pub fn summary_line(s: &Summary) -> String {
    let (o, tot, sd, nd) = (
        s.oracle_scenarios,
        s.total_scenarios,
        s.synthetic_def_scenarios,
        s.no_def_scenarios,
    );
    let (syn_ids, cited) = (s.synthetic_only_ids, s.cited_ids);
    format!(
        "synthetic-ids: {o}/{tot} scenarios use oracle defs ({sd} synthetic-def, {nd} no-def); {syn_ids}/{cited} cited CR ids are synthetic-only"
    )
}
