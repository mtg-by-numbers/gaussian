//! `gx-scenario::run::files`: running the corpus's files and the mutation
//! check over their results ([`prove`]).

use super::*;
use std::collections::BTreeSet;

/// One scenario file's result, as the ledger reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunResult {
    /// Path relative to the repo root.
    pub path: String,
    pub name: String,
    pub cites: Vec<String>,
    pub seats: u8,
    pub outcome: Outcome,
    /// How [`prove_by`] credited the result's ids; [`Credit::Own`] for a
    /// result it did not split.
    pub credit: Credit,
}

/// How the mutation check credited a result's ids (16 "One id per kill").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Credit {
    /// The ids' own kills, at least one of them a wrong branch at a
    /// production site that is not a switch-off and that no other id shares
    /// (the edge grade).
    #[default]
    Own,
    /// A `Pass` whose every crediting kill is a [`switch_off`] mutant:
    /// it proves the rule is there, not that its edges are right.
    SwitchOff,
    /// A `Pass` whose every crediting kill is a wrong engine with no
    /// production site (no engine point, no compile toggle): the fixture
    /// rewrites the store or the card around the call, and no production
    /// line is altered (16 "Fixture only").
    Fixture,
    /// A `Pass` credited by a kill that the same wrong engine also credits
    /// to another id of the same scenario (16 "One id per kill").
    SharedKill,
    /// A `NotImpl`: a row naming several cited ids killed the scenario,
    /// and its credit went to another id. The ledger reads `partial`.
    Shared,
}

/// Whether a mutant's bare name says it switches its whole rule off: it
/// starts `No` and a capital, `Never` or `Skip`, or ends `Ignored`,
/// `Skipped` or `Off` (16 "Switch-off only"). A naming rule, not a proof:
/// a mutant that changes an edge of a rule takes a name that says which.
pub fn switch_off(name: &str) -> bool {
    let b = name.as_bytes();
    (b.len() > 2 && name.starts_with("No") && b[2].is_ascii_uppercase())
        || name.starts_with("Never")
        || name.starts_with("Skip")
        || ["Ignored", "Skipped", "Off"]
            .iter()
            .any(|s| name.ends_with(s))
}

/// Whether a wrong engine alters a production line: it turns on a gx-core
/// engine point or a front-end or compile toggle. One that does neither is
/// fixture only (16 "Fixture only").
pub fn has_site(m: engine::Mutation) -> bool {
    m.engine_point().is_some() || m.compile_toggle().is_some()
}

/// The scenario file stem for a [`RunResult`], falling back to `r.name`.
fn stem(r: &RunResult) -> &str {
    Path::new(&r.path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&r.name)
}

/// The mutation check over the real engine's results (#807):
/// [`prove_by`] over every [`engine::Mutation`] (rule-wide and claim-scoped),
/// each run on a fresh [`CoreEngine::mutant`]. A mutant that panics counts as
/// [`Failure::Panic`].
pub fn prove(root: &Path, pin: &Pin, good: Vec<RunResult>) -> Vec<RunResult> {
    prove_recording(root, pin, good, &mut |_, _, _| {})
}

/// The first `[expect]` fact a failed run found differing, as one line
/// (`expected <fact>, engine has <value>`), or `None` when no fact differed.
pub fn first_differing(res: &RunResult) -> Option<String> {
    let Outcome::Fail(ps) = &res.outcome else {
        return None;
    };
    ps.iter()
        .find(|p| p.msg.starts_with("expected ") && p.msg.contains(", engine has "))
        .map(|p| p.msg.clone())
}

/// [`prove`], telling `sink` each run it makes: the wrong engine, the scenario
/// path and, when the run failed on an expectation, [`first_differing`]
/// (`gx-ledger --alike` reads these runs, and makes no other).
pub fn prove_recording(
    root: &Path,
    pin: &Pin,
    good: Vec<RunResult>,
    sink: &mut dyn FnMut(engine::Mutation, &str, Option<String>),
) -> Vec<RunResult> {
    let mutants: Vec<(engine::Mutation, &[&str])> = engine::Mutation::all().collect();
    let scoped: Vec<(engine::Mutation, &[&str], &[&str])> = engine::Mutation::scoped().collect();
    prove_graded(good, &mutants, &scoped, has_site, |m, r| {
        let (cause, fact) = run_mutant(root, pin, &r.path, m);
        sink(m, &r.path, fact);
        cause
    })
}

/// How many threads a run inside one test uses: `GX_RUN_THREADS`, else
/// `RUST_TEST_THREADS` (Bazel sets it to what its `cpu:N` tag reserves), else the
/// cores up to 8.
pub fn threads() -> usize {
    ["GX_RUN_THREADS", "RUST_TEST_THREADS"]
        .iter()
        .find_map(|k| std::env::var(k).ok()?.parse().ok())
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get().min(8)))
        .max(1)
}

/// `f` over `items` on `n` threads, results in the order of `items`.
pub fn par_map<T: Sync, R: Send>(items: &[T], n: usize, f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut got: Vec<(usize, R)> = std::thread::scope(|sc| {
        let work = || {
            let mut mine = Vec::new();
            loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(x) = items.get(i) else { break mine };
                mine.push((i, f(x)));
            }
        };
        let hs: Vec<_> = (0..n.min(items.len()).max(1))
            .map(|_| sc.spawn(work))
            .collect();
        hs.into_iter()
            .flat_map(|h| h.join().expect("run thread"))
            .collect()
    });
    got.sort_by_key(|g| g.0);
    got.into_iter().map(|g| g.1).collect()
}

/// What a wrong-engine run shows the mutation check: [`run_mutant`]'s answer.
pub type Shown = (Option<Failure>, Option<String>);

/// [`prove_recording`] with the wrong-engine runs made by `run` (a wrong engine and a
/// scenario path; a caller that made one already hands it back), over [`threads`]: a
/// first pass of [`prove_by`] lists the runs it would make, they run in parallel, and a
/// second pass reads them back, so what is run and what is credited stay the one rule.
pub fn prove_recording_with(
    good: Vec<RunResult>,
    sink: &mut dyn FnMut(engine::Mutation, &str, Option<String>),
    run: impl Fn(engine::Mutation, &str) -> Shown + Sync,
) -> Vec<RunResult> {
    let mutants: Vec<(engine::Mutation, &[&str])> = engine::Mutation::all().collect();
    let scoped: Vec<(engine::Mutation, &[&str], &[&str])> = engine::Mutation::scoped().collect();
    let mut jobs: Vec<(engine::Mutation, String)> = Vec::new();
    prove_graded(good.clone(), &mutants, &scoped, has_site, |m, r| {
        jobs.push((m, r.path.clone()));
        None
    });
    let done = par_map(&jobs, threads(), |(m, p)| run(*m, p));
    let mut at = 0;
    prove_graded(good, &mutants, &scoped, has_site, |m, r| {
        let (cause, fact) = done[at].clone();
        debug_assert!(jobs[at].1 == r.path && format!("{m}") == format!("{}", jobs[at].0));
        at += 1;
        sink(m, &r.path, fact);
        cause
    })
}

/// One scenario on one wrong engine: the cause (a panic is [`Failure::Panic`])
/// and, for an expectation failure, [`first_differing`].
pub fn run_mutant(root: &Path, pin: &Pin, rel: &str, m: engine::Mutation) -> Shown {
    shown(run_mutant_whole(root, pin, rel, m).as_ref())
}

/// [`run_mutant`]'s answer from the run itself ([`run_mutant_whole`]).
pub fn shown(run: Option<&(RunResult, Option<Failure>)>) -> Shown {
    let Some((res, cause)) = run else {
        return (Some(Failure::Panic), None);
    };
    let fact = (*cause == Some(Failure::Expectation))
        .then(|| first_differing(res))
        .flatten();
    (*cause, fact)
}

/// One scenario on one wrong engine, with the whole result; `None` when it panicked.
pub fn run_mutant_whole(
    root: &Path,
    pin: &Pin,
    rel: &str,
    m: engine::Mutation,
) -> Option<(RunResult, Option<Failure>)> {
    let path = root.join(rel);
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run_file_traced(root, &path, pin, &mut CoreEngine::mutant(m))
    }))
    .ok()
}

/// The mutation check (#807): a passing scenario proves a
/// cited id X only when a mutant whose row names X makes that scenario
/// fail on an `[expect]` fact (`kill` returns [`Failure::Expectation`]). A
/// rule-wide row (`mutants`) is tried on every passing scenario that cites
/// any of its ids; a claim-scoped row (`scoped`) is tried only on its named
/// scenario stems. A refusal, a spent budget, an observation error, an open
/// decision or a panic credits nothing.
///
/// One id per kill (16 "One id per kill"): a kill credits the first id the
/// scenario cites that the row names, and no other. A cited id the row also
/// names, which no kill of its own credits, is split out as a `NotImpl`
/// with [`Credit::Shared`] (the ledger reads `partial (shared mutant)`).
/// The proven ids are split by how they were proven: a `Pass` with
/// [`Credit::Own`], and a `Pass` with [`Credit::SwitchOff`] for the ids
/// whose every crediting kill is a [`switch_off`] mutant. The rest of the
/// cites go to a `NotImpl` with the reason (and the non-crediting kills, by
/// cause), which the ledger counts as `dry` (16 "Dry proves nothing").
/// Every other result is kept.
pub fn prove_by<M: Copy + std::fmt::Debug>(
    good: Vec<RunResult>,
    mutants: &[(M, &[&str])],
    scoped: &[(M, &[&str], &[&str])],
    kill: impl FnMut(M, &RunResult) -> Option<Failure>,
) -> Vec<RunResult> {
    prove_graded(good, mutants, scoped, |_| true, kill)
}

/// One own kill: the id it credits, the wrong engine's name, whether the
/// wrong engine has a production site and whether it is a switch-off.
type Kill<'a> = (&'a str, String, bool, bool);

/// The [`Credit`] of every id the kills credit, in one scenario. A wrong engine
/// that credits more than one id of the scenario (through several rows) shares
/// its kill: it proves none of them alone.
fn grade_kills<'a>(kills: &[Kill<'a>]) -> BTreeMap<&'a str, Credit> {
    let mut credits: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (id, name, _, _) in kills {
        credits.entry(name).or_default().insert(id);
    }
    let mut own = BTreeMap::new();
    for id in kills.iter().map(|k| k.0).collect::<BTreeSet<_>>() {
        let mine: Vec<&Kill> = kills.iter().filter(|k| k.0 == id).collect();
        let shared = |k: &&Kill| credits[k.1.as_str()].len() > 1;
        let grade = if mine.iter().any(|k| k.2 && !k.3 && !shared(k)) {
            Credit::Own
        } else if mine.iter().all(|k| !k.2) {
            Credit::Fixture
        } else if mine.iter().any(shared) {
            Credit::SharedKill
        } else {
            Credit::SwitchOff
        };
        own.insert(id, grade);
    }
    own
}

/// [`prove_by`] with the grade of each proof: `site` says whether a wrong
/// engine alters a production line (an engine point or a compile toggle).
/// An id's kills in one scenario give it one [`Credit`]: [`Credit::Own`]
/// when one kill is at a production site, is not a switch-off and credits no
/// other id; else [`Credit::Fixture`] when no kill is at a production site;
/// else [`Credit::SharedKill`] when a kill also credits another id, else
/// [`Credit::SwitchOff`].
pub fn prove_graded<M: Copy + std::fmt::Debug>(
    good: Vec<RunResult>,
    mutants: &[(M, &[&str])],
    scoped: &[(M, &[&str], &[&str])],
    site: impl Fn(M) -> bool,
    mut kill: impl FnMut(M, &RunResult) -> Option<Failure>,
) -> Vec<RunResult> {
    let mut out = Vec::with_capacity(good.len());
    for r in good {
        if r.outcome != Outcome::Pass {
            out.push(r);
            continue;
        }
        let mut kills: Vec<Kill> = Vec::new();
        let mut lent: Vec<&str> = Vec::new();
        let mut other: Vec<String> = Vec::new();
        let s = stem(&r);
        let rows = mutants.iter().map(|&(m, ids)| (m, ids)).chain(
            scoped
                .iter()
                .filter(|(_, _, stems)| stems.contains(&s))
                .map(|&(m, ids, _)| (m, ids)),
        );
        for (m, ids) in rows {
            let named: Vec<&str> = r
                .cites
                .iter()
                .map(String::as_str)
                .filter(|c| ids.contains(c))
                .collect();
            let Some((&first, rest)) = named.split_first() else {
                continue;
            };
            match kill(m, &r) {
                Some(Failure::Expectation) => {
                    let name = format!("{m:?}").trim_matches('"').to_string();
                    let off = switch_off(&name);
                    kills.push((first, name, site(m), off));
                    lent.extend(rest);
                }
                Some(f) => other.push(format!("{m:?}: {}", f.word())),
                None => {}
            }
        }
        let own = grade_kills(&kills);
        split_result(&r, &own, &lent, &other, &mut out);
    }
    out
}

/// One passing result split by how the mutation check credited its cites: the
/// unproven (a `NotImpl`), the shared ([`Credit::Shared`]) and each grade.
fn split_result(
    r: &RunResult,
    own: &BTreeMap<&str, Credit>,
    lent: &[&str],
    other: &[String],
    out: &mut Vec<RunResult>,
) {
    let pick = |want: &dyn Fn(&str) -> bool| -> Vec<String> {
        r.cites.iter().filter(|c| want(c)).cloned().collect()
    };
    let unproven = pick(&|c| !own.contains_key(c) && !lent.contains(&c));
    let shared = pick(&|c| !own.contains_key(c) && lent.contains(&c));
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
    if !shared.is_empty() {
        out.push(RunResult {
            outcome: Outcome::NotImpl(vec![Problem {
                line: 0,
                msg: format!(
                    "passes, but only a mutant row shared with another cited id fails it for CR {}: the kill credits the other id",
                    shared.join(" ")
                ),
            }]),
            cites: shared,
            credit: Credit::Shared,
            ..r.clone()
        });
    }
    for grade in [
        Credit::SwitchOff,
        Credit::Fixture,
        Credit::SharedKill,
        Credit::Own,
    ] {
        let ids = pick(&|c| own.get(c) == Some(&grade));
        if !ids.is_empty() {
            out.push(RunResult {
                cites: ids,
                credit: grade,
                ..r.clone()
            });
        }
    }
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
    run_real_on(root, pin, 1)
}

/// [`run_real`] over [`threads`], results in file order.
pub fn run_real_par(root: &Path, pin: &Pin) -> Vec<RunResult> {
    run_real_on(root, pin, threads())
}

/// [`run_real`] over `n` threads. A scenario the engine panics on is a `Fail` that says
/// so, so one panic neither loses its scenario's name nor the other results.
fn run_real_on(root: &Path, pin: &Pin, n: usize) -> Vec<RunResult> {
    par_map(&files(root), n, |p| {
        let run = || run_file(root, p, pin, &mut CoreEngine::new());
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).unwrap_or_else(|_| RunResult {
            path: p.strip_prefix(root).unwrap_or(p).display().to_string(),
            name: stem_of(p),
            cites: Vec::new(),
            seats: 0,
            outcome: Outcome::Fail(vec![Problem {
                line: 0,
                msg: "the real engine panicked".into(),
            }]),
            credit: Credit::Own,
        })
    })
}

/// The file's stem, or nothing.
fn stem_of(p: &Path) -> String {
    p.file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned())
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
                    credit: Credit::Own,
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
                    credit: Credit::Own,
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
        let label = engine.label();
        let ran = super::monitors::scope(&label, &rel, || run_traced(&sc, pin, engine));
        engine::acted::note((&label, &rel), &sc, ran.0.name(), |n| engine.acted(n));
        ran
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
            credit: Credit::Own,
        },
        failure,
    )
}
