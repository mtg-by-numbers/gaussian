//! `gx-scenario::run::files`: running the corpus's files and the mutation
//! check over their results ([`prove`], REVIEW-228 F4).

use super::*;

/// One scenario file's result, as the ledger reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunResult {
    /// Path relative to the repo root.
    pub path: String,
    pub name: String,
    pub cites: Vec<String>,
    pub seats: u8,
    pub outcome: Outcome,
}

/// The mutation check over the real engine's results (REVIEW-228 F4): a
/// passing scenario proves only the cited ids that some [`engine::Mutation`]
/// naming them makes it fail. Each pass is split in two: a `Pass` citing the
/// proven ids, and a `NotImpl` citing the rest with the reason, which the
/// ledger counts as `dry` (16 "Dry proves nothing"). Every other result is kept.
pub fn prove(root: &Path, pin: &Pin, good: Vec<RunResult>) -> Vec<RunResult> {
    let mut out = Vec::with_capacity(good.len());
    for r in good {
        if r.outcome != Outcome::Pass {
            out.push(r);
            continue;
        }
        let mut killed: Vec<&str> = Vec::new();
        for (m, ids) in engine::Mutation::all() {
            if !r.cites.iter().any(|c| ids.contains(&c.as_str())) {
                continue;
            }
            let bad = run_file(root, &root.join(&r.path), pin, &mut CoreEngine::mutant(m));
            if matches!(bad.outcome, Outcome::Fail(_)) {
                killed.extend(ids.iter().copied());
            }
        }
        let (proven, unproven): (Vec<String>, Vec<String>) = r
            .cites
            .iter()
            .cloned()
            .partition(|c| killed.contains(&c.as_str()));
        if !unproven.is_empty() {
            out.push(RunResult {
                cites: unproven.clone(),
                outcome: Outcome::NotImpl(vec![Problem {
                    line: 0,
                    msg: format!(
                        "passes, but no mutation it fails on breaks CR {}",
                        unproven.join(" ")
                    ),
                }]),
                ..r.clone()
            });
        }
        if !proven.is_empty() {
            out.push(RunResult { cites: proven, ..r });
        }
    }
    out
}

/// Every `scenarios/**/*.scn` under `root`, sorted by path.
pub fn files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.join("scenarios")];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "scn") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// Parses and runs one file; layout problems (name, directory) count as invalid.
pub fn run_file<E: Engine>(root: &Path, path: &Path, pin: &Pin, engine: &mut E) -> RunResult {
    let rel = path
        .strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/");
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            return RunResult {
                path: rel,
                name: String::new(),
                cites: Vec::new(),
                seats: 0,
                outcome: Outcome::Invalid(vec![Problem {
                    line: 0,
                    msg: format!("unreadable: {e}"),
                }]),
            };
        }
    };
    let sc = match dsl::parse(&text) {
        Ok(sc) => sc,
        Err(p) => {
            return RunResult {
                path: rel,
                name: String::new(),
                cites: Vec::new(),
                seats: 0,
                outcome: Outcome::Invalid(vec![p]),
            };
        }
    };
    let mut layout = Vec::new();
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned());
    if stem.as_deref() != Some(sc.name.as_str()) {
        layout.push(Problem {
            line: 0,
            msg: format!("file name must be {}.scn", sc.name),
        });
    }
    let group = &sc.cites[0].item[..3];
    let dir = path
        .parent()
        .and_then(|d| d.file_name())
        .map(|d| d.to_string_lossy().into_owned());
    if dir.as_deref() != Some(group) {
        layout.push(Problem {
            line: 0,
            msg: format!("first cited id is in group {group}: file belongs in scenarios/{group}/"),
        });
    }
    let outcome = if layout.is_empty() {
        run(&sc, pin, engine)
    } else {
        Outcome::Invalid(layout)
    };
    RunResult {
        path: rel,
        cites: sc.cited().into_iter().map(str::to_string).collect(),
        name: sc.name,
        seats: sc.seats,
        outcome,
    }
}
