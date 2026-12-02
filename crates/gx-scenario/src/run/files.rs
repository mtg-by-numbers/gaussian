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

/// The scenario file stem for a [`RunResult`], falling back to `r.name`.
fn stem(r: &RunResult) -> &str {
    Path::new(&r.path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&r.name)
}

/// The mutation check over the real engine's results (REVIEW-228 F4, #807):
/// [`prove_by`] over every [`engine::Mutation`] (rule-wide and claim-scoped),
/// each run on a fresh [`CoreEngine::mutant`]. A mutant that panics counts as
/// [`Failure::Panic`].
pub fn prove(root: &Path, pin: &Pin, good: Vec<RunResult>) -> Vec<RunResult> {
    let mutants: Vec<(engine::Mutation, &[&str])> = engine::Mutation::all().collect();
    let scoped: Vec<(engine::Mutation, &[&str], &[&str])> = engine::Mutation::scoped().collect();
    prove_by(good, &mutants, &scoped, |m, r| {
        let path = root.join(&r.path);
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run_file_traced(root, &path, pin, &mut CoreEngine::mutant(m)).1
        }))
        .unwrap_or(Some(Failure::Panic))
    })
}

/// The mutation check (REVIEW-228 F4, #807): a passing scenario proves a
/// cited id X only when some mutant whose row names X makes that scenario
/// fail on an `[expect]` fact (`kill` returns [`Failure::Expectation`]). A
/// rule-wide row (`mutants`) is tried on every passing scenario that cites
/// any of its ids; a claim-scoped row (`scoped`) is tried only on its named
/// scenario stems and credits only those scenarios for the ids of the row
/// they cite. A refusal, a spent budget, an observation error, an open
/// decision or a panic credits nothing, and a row's other ids are never
/// credited by a kill of a scenario that does not cite them. Each pass is
/// split in two: a `Pass` citing the proven ids, and a `NotImpl` citing the
/// rest with the reason (and the non-crediting kills, by cause), which the
/// ledger counts as `dry` (16 "Dry proves nothing"). Every other result is
/// kept.
pub fn prove_by<M: Copy + std::fmt::Debug>(
    good: Vec<RunResult>,
    mutants: &[(M, &[&str])],
    scoped: &[(M, &[&str], &[&str])],
    mut kill: impl FnMut(M, &RunResult) -> Option<Failure>,
) -> Vec<RunResult> {
    let mut out = Vec::with_capacity(good.len());
    for r in good {
        if r.outcome != Outcome::Pass {
            out.push(r);
            continue;
        }
        let mut killed: Vec<&str> = Vec::new();
        let mut other: Vec<String> = Vec::new();
        for (m, ids) in mutants {
            if !r.cites.iter().any(|c| ids.contains(&c.as_str())) {
                continue;
            }
            match kill(*m, &r) {
                Some(Failure::Expectation) => killed.extend(ids.iter().copied()),
                Some(f) => other.push(format!("{m:?}: {}", f.word())),
                None => {}
            }
        }
        let s = stem(&r);
        for (m, ids, stems) in scoped {
            if !stems.contains(&s) || !r.cites.iter().any(|c| ids.contains(&c.as_str())) {
                continue;
            }
            match kill(*m, &r) {
                Some(Failure::Expectation) => killed.extend(ids.iter().copied()),
                Some(f) => other.push(format!("{m:?}: {}", f.word())),
                None => {}
            }
        }
        let (proven, unproven): (Vec<String>, Vec<String>) = r
            .cites
            .iter()
            .cloned()
            .partition(|c| killed.contains(&c.as_str()));
        if !unproven.is_empty() {
            let why = if other.is_empty() {
                String::new()
            } else {
                format!(" (kills that are not an expectation: {})", other.join(", "))
            };
            out.push(RunResult {
                cites: unproven.clone(),
                outcome: Outcome::NotImpl(vec![Problem {
                    line: 0,
                    msg: format!(
                        "passes, but no mutation fails it on an expectation for CR {}{why}",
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

/// Runs every scenario file under `root` once on a fresh [`CoreEngine`],
/// without mutation checks or ledger output.
pub fn run_real(root: &Path, pin: &Pin) -> Vec<RunResult> {
    files(root)
        .iter()
        .map(|p| run_file(root, p, pin, &mut CoreEngine::new()))
        .collect()
}

/// Replaces tabs and line breaks with spaces so a verdict fits on one TSV line.
fn clean_field(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\t' | '\n' | '\r' => ' ',
            _ => c,
        })
        .collect()
}

/// Formats one tab-separated verdict line for `gx-ledger --files`:
/// `path`, outcome (`pass`, `fail`, `dry`, `invalid`, `not-impl`, `panic`),
/// cause (`Failure::word` or `-`), and the first problem's line number and
/// message with tabs and newlines replaced by spaces (or `-`).
pub fn verdict_line(result: &RunResult, failure: Option<Failure>) -> String {
    let outcome = if failure == Some(Failure::Panic) {
        "panic"
    } else {
        result.outcome.name()
    };
    let cause = failure.map_or("-", Failure::word);
    let first = match &result.outcome {
        Outcome::Fail(ps) | Outcome::Invalid(ps) | Outcome::NotImpl(ps) => ps.first(),
        Outcome::Pass | Outcome::Dry => None,
    };
    let detail = first.map_or_else(|| "-".to_string(), |p| clean_field(&p.to_string()));
    format!(
        "{}\t{outcome}\t{cause}\t{detail}",
        clean_field(&result.path)
    )
}

/// Parses and runs one file; layout problems (name, directory) count as invalid.
pub fn run_file<E: Engine>(root: &Path, path: &Path, pin: &Pin, engine: &mut E) -> RunResult {
    run_file_traced(root, path, pin, engine).0
}

/// [`run_file`], with the [`Failure`] cause when the outcome is a `Fail`.
pub fn run_file_traced<E: Engine>(
    root: &Path,
    path: &Path,
    pin: &Pin,
    engine: &mut E,
) -> (RunResult, Option<Failure>) {
    let rel = path
        .strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/");
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            let outcome = Outcome::Invalid(vec![Problem {
                line: 0,
                msg: format!("unreadable: {e}"),
            }]);
            return (
                RunResult {
                    path: rel,
                    name: String::new(),
                    cites: Vec::new(),
                    seats: 0,
                    outcome,
                },
                None,
            );
        }
    };
    let sc = match dsl::parse(&text) {
        Ok(sc) => sc,
        Err(p) => {
            return (
                RunResult {
                    path: rel,
                    name: String::new(),
                    cites: Vec::new(),
                    seats: 0,
                    outcome: Outcome::Invalid(vec![p]),
                },
                None,
            );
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
    let (outcome, failure) = if layout.is_empty() {
        run_traced(&sc, pin, engine)
    } else {
        (Outcome::Invalid(layout), None)
    };
    (
        RunResult {
            path: rel,
            cites: sc.cited().into_iter().map(str::to_string).collect(),
            name: sc.name,
            seats: sc.seats,
            outcome,
        },
        failure,
    )
}
