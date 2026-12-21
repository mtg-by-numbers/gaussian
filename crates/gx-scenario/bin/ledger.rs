//! `gx-ledger`: runs every scenario on gaussian's [`run::CoreEngine`] and writes the CR ledger.
//!
//! Design: [16-scenarios.md](../../../docs/hld/16-scenarios.md) (Data: the report).
//!
//! ```sh
//! cargo run -p gx-scenario --bin gx-ledger                # writes .spike/ledger.tsv
//! .bin/bazelisk run //crates/gx-scenario:gx_ledger          # the same through Bazel
//! cargo run -p gx-scenario --bin gx-ledger -- --tickets .spike/tickets
//! cargo run -p gx-scenario --bin gx-ledger -- --affected crates/gx-core/src/control/sba.rs
//! cargo run -p gx-scenario --bin gx-ledger -- --run-only
//! cargo run -p gx-scenario --bin gx-ledger -- --suggest-cites
//! cargo run -p gx-scenario --bin gx-ledger -- --titles
//! cargo run -p gx-scenario --bin gx-ledger -- --synthetic-ids
//! cargo run -p gx-scenario --bin gx-ledger -- --alike
//! cargo run -p gx-scenario --bin gx-ledger -- --files scenarios/119/a-duel-starts-at-twenty.scn
//! cargo run -p gx-scenario --bin gx-ledger -- --forced-picks --seeds 8
//! ```
//!
//! `--forced-picks` runs every scenario once on the real engine, then `--seeds N`
//! (default 4; `--seeds` implies the mode) whole offers games, and prints each posed decision whose answers
//! cannot differ, one line per routine, and the count line ([`ledger::forced`], #6626).
//!
//! `--checked FILE` (with the full ledger only) also writes the Oracle ids that real-card
//! scenarios name when a wrong engine kills the scenario, one per line ([`ledger::checked`]).
//!
//! `--run-only` runs each scenario once on the real engine without mutation checks or
//! ledger output; it is the corpus coverage input.
//!
//! `--monitors` (before `--files`) arms the rules monitors (`run::monitors`) for every scenario
//! run of the mode and prints one `monitor` line per invariant a run broke, after the mode's own
//! output: the engine (`real` or the wrong engine), the path, the invariant id, its clause, the
//! first check that saw it, a detail word and the count. A report; the exit status is the mode's.
//!
//! `--copies` (before `--files`) turns on the position-copy checks (`run::copies`) for every
//! scenario run of the mode: each listed answer of each decision a run reaches is applied to a
//! copy. One `copy` line per finding (the engine, the path, the invariant id, what was seen, the
//! decision of the run that first showed it and the count), then one `copied` line per engine
//! with what its copies covered, lists cut to a sample included. A report, as `--monitors` is.
//!
//! `--files PATH...` runs only the named repo-relative scenario files on the real engine
//! and prints one tab-separated verdict line per file; it is the red-first proof's runner.
//! `--mutant NAME --files PATH...` runs them on that wrong engine instead: a `fail` with
//! cause `expectation` is the kill a mutant row needs.
//!
//! `--suggest-cites` runs the normal derivation without writing the TSV and prints, to
//! stdout, one sorted `scenario<TAB>id<TAB>mutant` line wherever a mutant whose row names
//! an id (rule-wide or claim-scoped) fails a passing scenario on an expectation, the
//! scenario does not cite the id, and the id is not `follows`, `n/a` or `deferred`.
//! `--alike` prints the wrong engines that are copies of one another (see
//! [`ledger::alike`]): one line per group, largest first, less the pairs
//! `scenarios/alike.txt` lists as two mistakes; a listed pair that is gone is exit 1. `--titles` does the same derivation and prints, in CR order, one
//! `id<TAB>subrules<TAB>scenarios` line per uncited bare title that is open while every
//! subrule follows, is `n/a` or is `deferred` (at least one follows): the titles a
//! scenario could close. Both print the usual summary to stderr, and reject every other
//! mode flag.
//!
//! Run it in a debug build: a release build (`--release`, Bazel `-c opt`) compiles the engine
//! points out (`gx_state::mutant::LIVE` is false), so every mode that runs mutants exits 2
//! rather than read engine-point rows as `not-impl`. `--run-only`, `--affected` and `--files`
//! without `--mutant` run no mutant and work in either profile.
//!
//! Exit status 1 when a scenario is invalid or fails, or a rule map has a problem
//! (`--files` exits 0 whatever the verdicts are, and 2 on a usage error, missing file
//! or missing repo root).
//! Diagnostics go to stderr; stdout carries the summary, with `--affected` only the
//! affected scenario paths, or with `--files` one verdict line per file.

gx_alloc::install!(root);

use gx_scenario::ledger::suggest;
use gx_scenario::{dsl, ledger, run};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// True when engine points are registered but compiled out, so a mutant run would
/// silently kill nothing.
fn points_compiled_out(live: bool, registered: bool) -> bool {
    registered && !live
}

/// Whether this invocation runs a mutant: the full ledger and its `--suggest-cites` and
/// `--titles` derivations, or `--files` with `--mutant`. `--run-only`, `--affected`,
/// `--synthetic-ids` and plain `--files` run only the real (or dry) engine or parse files.
fn runs_mutants(a: &Args) -> bool {
    !a.run_only
        && !a.synthetic_ids
        && !a.forced_picks
        && a.affected.is_empty()
        && (a.files.is_empty() || a.mutant.is_some())
}

/// The command line.
#[derive(Default)]
struct Args {
    out: Option<PathBuf>,
    tickets: Option<PathBuf>,
    checked: Option<PathBuf>,
    affected: Vec<String>,
    files: Vec<String>,
    mutant: Option<String>,
    run_only: bool,
    suggest_cites: bool,
    titles: bool,
    synthetic_ids: bool,
    alike: bool,
    forced_picks: bool,
    seeds: Option<u64>,
    monitors: bool,
    copies: bool,
}

fn reject_mode_flags(mode: &str, a: &Args, affected_seen: bool) -> Result<(), String> {
    if affected_seen {
        return Err(format!("{mode} cannot be combined with --affected"));
    }
    if a.out.is_some() {
        return Err(format!("{mode} cannot be combined with --out"));
    }
    if a.tickets.is_some() {
        return Err(format!("{mode} cannot be combined with --tickets"));
    }
    if a.checked.is_some() {
        return Err(format!("{mode} cannot be combined with --checked"));
    }
    Ok(())
}

/// The path after `flag`.
fn path_of(it: &mut std::slice::Iter<'_, String>, flag: &str) -> Result<PathBuf, String> {
    it.next()
        .map(PathBuf::from)
        .ok_or_else(|| format!("{flag} needs a path"))
}

/// `--forced-picks`, or `--seeds N` (the offers games it plays, 4 by default; it implies
/// it); any other argument is unknown.
fn forced_flag(
    a: &mut Args,
    flag: &str,
    it: &mut std::slice::Iter<'_, String>,
) -> Result<(), String> {
    match flag {
        "--forced-picks" => a.forced_picks = true,
        "--monitors" => a.monitors = true,
        "--copies" => a.copies = true,
        "--seeds" => {
            let n = it.next().and_then(|v| v.parse().ok());
            a.seeds = Some(n.ok_or("--seeds needs a number")?);
            a.forced_picks = true;
        }
        other => return Err(format!("unknown argument {other:?}")),
    }
    Ok(())
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut a = Args::default();
    let mut affected_seen = false;
    let mut files_seen = false;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--out" => a.out = Some(PathBuf::from(it.next().ok_or("--out needs a path")?)),
            "--tickets" => {
                a.tickets = Some(PathBuf::from(it.next().ok_or("--tickets needs a path")?));
            }
            "--checked" => a.checked = Some(path_of(&mut it, "--checked")?),
            "--affected" => {
                affected_seen = true;
                a.affected.extend(it.by_ref().cloned());
            }
            "--files" => {
                files_seen = true;
                for next in it.by_ref() {
                    if next.starts_with("--") {
                        return Err(format!("--files cannot be combined with {next}"));
                    }
                    a.files.push(next.clone());
                }
            }
            "--run-only" => a.run_only = true,
            "--suggest-cites" => a.suggest_cites = true,
            "--titles" => a.titles = true,
            "--synthetic-ids" => a.synthetic_ids = true,
            "--alike" => a.alike = true,
            "--mutant" => {
                a.mutant = Some(it.next().ok_or("--mutant needs a name")?.clone());
            }
            other => forced_flag(&mut a, other, &mut it)?,
        }
    }
    if a.affected.iter().any(|x| x == "--files") {
        return Err("--files cannot be combined with --affected".into());
    }
    let modes = [
        (a.suggest_cites, "--suggest-cites"),
        (a.titles, "--titles"),
        (a.synthetic_ids, "--synthetic-ids"),
        (a.alike, "--alike"),
        (a.forced_picks, "--forced-picks"),
    ];
    for (on, mode) in modes {
        if !on {
            continue;
        }
        if files_seen || a.mutant.is_some() {
            return Err(format!(
                "{mode} cannot be combined with --files or --mutant"
            ));
        }
        if a.run_only {
            return Err(format!("{mode} cannot be combined with --run-only"));
        }
        if modes.iter().filter(|m| m.0).count() > 1 {
            return Err(format!(
                "{mode} cannot be combined with another report mode"
            ));
        }
        reject_mode_flags(mode, &a, affected_seen)?;
    }
    if a.run_only && files_seen {
        return Err("--run-only cannot be combined with --files".into());
    }
    if a.run_only {
        reject_mode_flags("--run-only", &a, affected_seen)?;
    }
    if a.mutant.is_some() && !files_seen {
        return Err("--mutant needs --files".into());
    }
    if files_seen {
        reject_mode_flags("--files", &a, affected_seen)?;
        if a.files.is_empty() {
            return Err("--files needs at least one path".into());
        }
    }
    Ok(a)
}

/// Prints each result's problems to stderr; returns how many are bad
/// (invalid or failing). Not-impl reasons go to stderr too, so stdout keeps
/// to the summary or the path list (16 "Affected scenarios").
fn report(results: &[run::RunResult]) -> usize {
    let mut bad = 0;
    for r in results {
        match &r.outcome {
            run::Outcome::NotImpl(ps) => {
                for p in ps {
                    eprintln!("{}: not-impl at {p}", r.path);
                }
            }
            run::Outcome::Invalid(ps) | run::Outcome::Fail(ps) => {
                bad += 1;
                for p in ps {
                    eprintln!("{}: {p}", r.path);
                }
            }
            run::Outcome::Pass | run::Outcome::Dry => {}
        }
    }
    bad
}

/// With `--checked`, writes the real cards a wrong engine's kill checked ([`ledger::checked`]).
fn write_checked(
    path: Option<&Path>,
    root: &Path,
    proved: &[run::RunResult],
) -> Result<(), String> {
    let Some(path) = path else { return Ok(()) };
    let ids = ledger::checked::ids(root, proved);
    std::fs::write(path, ledger::checked::text(&ids))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    println!("checked: {} real cards", ids.len());
    Ok(())
}

/// Writes the TSV report and, when asked, one ticket per row that needs one.
fn write(out: &Path, tickets: Option<&Path>, rows: &[ledger::Row]) -> Result<(), String> {
    let at = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir).map_err(|e| at(dir, e))?;
    }
    std::fs::write(out, ledger::tsv(rows)).map_err(|e| at(out, e))?;
    if let Some(dir) = tickets {
        std::fs::create_dir_all(dir).map_err(|e| at(dir, e))?;
        for r in rows {
            if let Some(t) = ledger::ticket(r) {
                let p = dir.join(format!("{}.md", r.id));
                std::fs::write(&p, t).map_err(|e| at(&p, e))?;
            }
        }
    }
    Ok(())
}

fn status(bad: usize) -> ExitCode {
    if bad == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "panic".to_string()
    }
}

/// Runs only the named repo-relative scenario files on the real engine,
/// printing one tab-separated verdict line per file to stdout.
fn run_files(
    root: &Path,
    pin: &ledger::Pin,
    files: &[String],
    mutation: run::engine::Mutation,
) -> ExitCode {
    let mut paths = Vec::with_capacity(files.len());
    for rel in files {
        let full = root.join(rel);
        if !full.is_file() {
            eprintln!("gx-ledger: {}: file not found", full.display());
            return ExitCode::from(2);
        }
        paths.push((rel.as_str(), full));
    }
    for (rel, full) in paths {
        let (res, cause) = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run::run_file_traced(root, &full, pin, &mut run::CoreEngine::mutant(mutation))
        })) {
            Ok(pair) => pair,
            Err(payload) => (
                run::RunResult {
                    path: rel.replace('\\', "/"),
                    name: String::new(),
                    cites: Vec::new(),
                    seats: 0,
                    outcome: run::Outcome::Fail(vec![dsl::Problem {
                        line: 0,
                        msg: panic_text(payload.as_ref()),
                    }]),
                    credit: run::Credit::Own,
                },
                Some(run::Failure::Panic),
            ),
        };
        println!("{}", run::verdict_line(&res, cause));
    }
    ExitCode::SUCCESS
}

/// Prints the `--suggest-cites` lines: mutant rows with an id worth citing,
/// run on every passing scenario that leaves such an id uncited.
fn suggest_cites(root: &Path, pin: &ledger::Pin, results: &[run::RunResult], rows: &[ledger::Row]) {
    let wanted: BTreeSet<String> = rows
        .iter()
        .filter(|r| {
            !matches!(
                r.status,
                ledger::Status::Follows | ledger::Status::NA | ledger::Status::Deferred
            )
        })
        .map(|r| r.id.clone())
        .collect();
    let mut mutants: Vec<(run::engine::Mutation, &[&str])> = run::engine::Mutation::all()
        .chain(run::engine::Mutation::scoped().map(|(m, ids, _)| (m, ids)))
        .collect();
    mutants.retain(|(_, ids)| ids.iter().any(|id| wanted.contains(*id)));
    let found = suggest::suggest_cites(results, &mutants, &wanted, |m, r| {
        let path = root.join(&r.path);
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run::run_file_traced(root, &path, pin, &mut run::CoreEngine::mutant(m)).1
        }))
        .unwrap_or(Some(run::Failure::Panic))
    });
    for s in found {
        println!("{}", s.line());
    }
}

/// Runs `--alike`: the wrong engines that fail the same scenarios on the same
/// first facts, from the runs the mutation check made plus each candidate pair's
/// runs on one another's scenarios, less the pairs `scenarios/alike.txt` lists.
/// One line per group, largest first:
/// `members<TAB>scenarios failed<TAB>scenario<TAB>fact<TAB>name [ids]...`.
/// A listed line whose pair is gone is a problem (exit 1).
fn alike(root: &Path, pin: &ledger::Pin, results: &[run::RunResult], bad: usize) -> ExitCode {
    let (wrongs, pairs) = ledger::alike::scan(root, pin, results);
    let (listed, mut problems) = ledger::alike::read_listed(root);
    let (found, stale) = ledger::alike::unlisted(&wrongs, &pairs, &listed);
    problems.extend(stale);
    for l in ledger::alike::lines(&wrongs, &found) {
        println!("{l}");
    }
    for p in &problems {
        eprintln!("{p}");
    }
    eprintln!(
        "{} wrong engines, {} alike pairs, {} listed, {} groups not listed",
        wrongs.len(),
        pairs.len(),
        listed.len(),
        found.len()
    );
    status(bad + problems.len())
}

/// Runs `--synthetic-ids` or `--forced-picks`, the modes that run no mutant and write no ledger.
fn scan(root: &Path, inputs: &ledger::Inputs, a: &Args) -> ExitCode {
    if a.forced_picks {
        forced_picks(root, &inputs.pin, a.seeds.unwrap_or(4))
    } else {
        synthetic_ids(root, inputs)
    }
}

/// Runs `--forced-picks`: the corpus, then `seeds` offers games (to turn 40).
fn forced_picks(root: &Path, pin: &ledger::Pin, seeds: u64) -> ExitCode {
    let (mut hits, ran) = ledger::forced::corpus(root, pin);
    eprintln!("forced-picks: {ran} scenarios run");
    match ledger::forced::offers(1, seeds, 40) {
        Ok(Some(h)) => hits.extend(h),
        Ok(None) => eprintln!("forced-picks: offers SKIP: the card-data release is absent"),
        Err(e) => {
            eprintln!("gx-ledger: offers: {e}");
            return ExitCode::FAILURE;
        }
    }
    for l in ledger::forced::lines(&hits) {
        println!("{l}");
    }
    ExitCode::SUCCESS
}

/// Runs `--synthetic-ids`: parses every scenario and prints the synthetic-only CR ids.
fn synthetic_ids(root: &Path, inputs: &ledger::Inputs) -> ExitCode {
    let rep = match ledger::synthetic::scan(root, &inputs.pin) {
        Ok(r) => r,
        Err(errs) => {
            for e in errs {
                eprintln!("gx-ledger: {e}");
            }
            return ExitCode::FAILURE;
        }
    };
    eprintln!("{}", ledger::synthetic::summary_line(&rep.summary));
    let _ = std::io::Write::write_all(
        &mut std::io::stdout().lock(),
        ledger::synthetic::tsv(&rep).as_bytes(),
    );
    status(inputs.problems.len())
}

/// Runs `--affected`: reads citations only on the dry engine (no engine run).
fn run_affected(root: &Path, inputs: &ledger::Inputs, affected: &[String]) -> ExitCode {
    let results: Vec<run::RunResult> = run::files(root)
        .iter()
        .map(|p| run::run_file(root, p, &inputs.pin, &mut run::DryEngine))
        .collect();
    let bad = inputs.problems.len() + report(&results);
    let changed: Vec<&str> = affected.iter().map(String::as_str).collect();
    for s in ledger::affected(&inputs.homes, &results, &changed) {
        println!("{s}");
    }
    status(bad)
}

/// The ratchet on fixture-only `follows` rows: prints each problem, returns how many.
fn fixture_ratchet(root: &Path, rows: &[ledger::Row]) -> usize {
    let (listed, mut problems) = ledger::strength::read_fixture(root);
    problems.extend(ledger::strength::fixture_problems(rows, &listed));
    for p in &problems {
        eprintln!("{p}");
    }
    problems.len()
}

/// `--monitors` and `--copies`: prints their reports when the mode has ended, after its own output.
struct MonitorReport(bool, bool);

impl MonitorReport {
    /// Arms the monitors and the copy checks when the arguments ask, and holds the reports
    /// until the mode ends.
    fn arm(args: Args) -> (Args, Self) {
        run::monitors::watch(args.monitors);
        run::copies::watch(args.copies);
        let on = (args.monitors, args.copies);
        (args, Self(on.0, on.1))
    }

    /// The `copy` lines, then one `copied` line per engine.
    fn copies() {
        let found = run::copies::found();
        for f in &found {
            println!("{}", f.line());
        }
        let tallies = run::copies::tallies();
        for (engine, t) in &tallies {
            println!(
                "copied\t{engine}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                t.runs, t.decisions, t.listed, t.applied, t.cut, t.left_out, t.unbuilt, t.no_chance
            );
        }
        eprintln!(
            "copies: {} findings in {} runs of {} engines",
            found.len(),
            tallies.values().map(|t| t.runs).sum::<u32>(),
            tallies.len()
        );
    }
}

impl Drop for MonitorReport {
    fn drop(&mut self) {
        if self.1 {
            Self::copies();
        }
        if !self.0 {
            return;
        }
        let found = run::monitors::found();
        for f in &found {
            println!("{}", f.line());
        }
        let runs = run::monitors::runs();
        for (engine, n) in &runs {
            println!("monitored\t{engine}\t{n}");
        }
        let total = runs.values().sum::<u32>();
        eprintln!(
            "monitors: {} findings in {total} runs of {} engines",
            found.len(),
            runs.len()
        );
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (args, _report) = match parse_args(&args) {
        Ok(a) => MonitorReport::arm(a),
        Err(e) => {
            eprintln!("gx-ledger: {e}");
            return ExitCode::from(2);
        }
    };
    let registered = run::engine::Mutation::variants().any(|m| m.engine_point().is_some());
    if runs_mutants(&args) && points_compiled_out(gx_state::mutant::LIVE, registered) {
        eprintln!(
            "gx-ledger: engine points are compiled out (gx_state::mutant::LIVE is false); run it in a debug build"
        );
        return ExitCode::from(2);
    }
    let Some(root) = ledger::root() else {
        eprintln!("gx-ledger: no repo root (tools/spike/cr-ids.txt) found");
        return ExitCode::from(2);
    };
    let inputs = match ledger::inputs(&root) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("gx-ledger: {e}");
            return ExitCode::from(2);
        }
    };
    for p in &inputs.problems {
        eprintln!("rule map: {p}");
    }
    if !args.files.is_empty() {
        let mutation = match args.mutant.as_deref().map(run::engine::Mutation::by_name) {
            None => run::engine::Mutation::None,
            Some(Some(m)) => m,
            Some(None) => {
                eprintln!("gx-ledger: no mutant row names {:?}", args.mutant);
                return ExitCode::from(2);
            }
        };
        return run_files(&root, &inputs.pin, &args.files, mutation);
    }
    if args.synthetic_ids || args.forced_picks {
        return scan(&root, &inputs, &args);
    }
    if !args.affected.is_empty() {
        return run_affected(&root, &inputs, &args.affected);
    }
    let results = run::run_real(&root, &inputs.pin);
    let bad = inputs.problems.len() + report(&results);
    if args.run_only {
        let pass = results
            .iter()
            .filter(|r| r.outcome == run::Outcome::Pass)
            .count();
        let not_passing = results.len() - pass;
        println!(
            "run-only: {} scenarios, {pass} pass, {not_passing} not passing",
            results.len()
        );
        return status(bad);
    }
    // Only the ids a mutation proves on an expectation count toward
    // `follows` (#807).
    if args.alike {
        return alike(&root, &inputs.pin, &results, bad);
    }
    let proved = run::prove(&root, &inputs.pin, results.clone());
    report(
        &proved
            .iter()
            .filter(|r| !results.contains(r))
            .cloned()
            .collect::<Vec<_>>(),
    );
    let rows = ledger::derive_with(
        &inputs.pin,
        &inputs.homes,
        &inputs.multi,
        &inputs.unobservable,
        &proved,
    );
    if args.suggest_cites || args.titles {
        eprintln!("{} scenarios; {}", results.len(), ledger::summary(&rows));
        if args.titles {
            for t in suggest::titles(&inputs.pin, &rows) {
                println!("{}", t.line());
            }
        } else {
            suggest_cites(&root, &inputs.pin, &results, &rows);
        }
        return status(bad);
    }
    let out = args.out.unwrap_or_else(|| root.join(".spike/ledger.tsv"));
    if let Err(e) = write(&out, args.tickets.as_deref(), &rows)
        .and_then(|()| write_checked(args.checked.as_deref(), &root, &proved))
    {
        eprintln!("gx-ledger: {e}");
        return ExitCode::from(2);
    }
    println!("{} scenarios; {}", results.len(), ledger::summary(&rows));
    println!("wrote {}", out.display());
    // The ratchet on fixture-only `follows` rows (16 "Follows by strength").
    status(bad + fixture_ratchet(&root, &rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiled_out_points_refuse_only_when_registered() {
        assert!(points_compiled_out(false, true));
        assert!(!points_compiled_out(true, true));
        assert!(!points_compiled_out(false, false));
        assert!(!points_compiled_out(true, false));
    }

    #[test]
    fn guard_covers_exactly_the_mutant_modes() {
        let go = |v: &[&str]| runs_mutants(&parse_args(&s(v)).expect("parses"));
        assert!(go(&[]));
        assert!(go(&["--suggest-cites"]));
        assert!(go(&["--titles"]));
        assert!(go(&["--mutant", "X", "--files", "a.scn"]));
        assert!(!go(&["--run-only"]));
        assert!(!go(&["--synthetic-ids"]));
        assert!(!go(&["--files", "a.scn"]));
        assert!(!go(&["--affected", "a.rs"]));
    }

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|x| (*x).to_string()).collect()
    }

    #[test]
    fn parse_run_only_and_rejects_conflicts() {
        let a = parse_args(&s(&["--run-only"])).expect("--run-only alone");
        assert!(a.run_only);
        assert!(a.out.is_none());
        assert!(a.tickets.is_none());
        assert!(a.affected.is_empty());

        assert!(parse_args(&s(&["--run-only", "--affected", "a.rs"])).is_err());
        assert!(parse_args(&s(&["--run-only", "--affected"])).is_err());
        assert!(parse_args(&s(&["--run-only", "--out", "out.tsv"])).is_err());
        assert!(parse_args(&s(&["--out", "out.tsv", "--run-only"])).is_err());
        assert!(parse_args(&s(&["--run-only", "--tickets", "dir"])).is_err());
        assert!(parse_args(&s(&["--run-only", "--files", "a.scn"])).is_err());
    }

    #[test]
    fn parse_files_and_rejects_conflicts() {
        let a = parse_args(&s(&["--files", "a.scn", "b.scn"])).expect("--files paths");
        assert_eq!(a.files, s(&["a.scn", "b.scn"]));
        assert!(!a.run_only);
        assert!(a.out.is_none());
        assert!(a.tickets.is_none());
        assert!(a.affected.is_empty());

        assert!(parse_args(&s(&["--files"])).is_err());
        assert!(parse_args(&s(&["--files", "a.scn", "--affected", "x.rs"])).is_err());
        assert!(parse_args(&s(&["--affected", "x.rs", "--files", "a.scn"])).is_err());
        assert!(parse_args(&s(&["--files", "a.scn", "--out", "out.tsv"])).is_err());
        assert!(parse_args(&s(&["--out", "out.tsv", "--files", "a.scn"])).is_err());
        assert!(parse_args(&s(&["--files", "a.scn", "--tickets", "dir"])).is_err());
        assert!(parse_args(&s(&["--tickets", "dir", "--files", "a.scn"])).is_err());
        assert!(parse_args(&s(&["--files", "a.scn", "--run-only"])).is_err());
    }

    #[test]
    fn parse_suggest_modes_and_reject_conflicts() {
        assert!(
            parse_args(&s(&["--suggest-cites"]))
                .expect("alone")
                .suggest_cites
        );
        assert!(parse_args(&s(&["--titles"])).expect("alone").titles);
        assert!(
            parse_args(&s(&["--synthetic-ids"]))
                .expect("alone")
                .synthetic_ids
        );
        for mode in ["--suggest-cites", "--titles", "--synthetic-ids"] {
            for other in [
                &["--run-only"][..],
                &["--out", "o.tsv"],
                &["--tickets", "d"],
                &["--affected", "a.rs"],
                &["--mutant", "X"],
                &["--files", "a.scn"],
            ] {
                let mut v = vec![mode];
                v.extend_from_slice(other);
                assert!(parse_args(&s(&v)).is_err(), "{v:?}");
                if other[0] == "--affected" {
                    continue; // --affected takes every later argument as a path
                }
                let mut w = other.to_vec();
                w.push(mode);
                assert!(parse_args(&s(&w)).is_err(), "{w:?}");
            }
        }
        assert!(parse_args(&s(&["--suggest-cites", "--titles"])).is_err());
        assert!(parse_args(&s(&["--titles", "--suggest-cites"])).is_err());
    }

    #[test]
    fn parse_alike_is_a_report_mode() {
        assert!(parse_args(&s(&["--alike"])).expect("alone").alike);
        assert!(runs_mutants(&parse_args(&s(&["--alike"])).expect("alone")));
        for other in [
            "--titles",
            "--suggest-cites",
            "--synthetic-ids",
            "--run-only",
        ] {
            assert!(parse_args(&s(&["--alike", other])).is_err(), "{other}");
            assert!(parse_args(&s(&[other, "--alike"])).is_err(), "{other}");
        }
        assert!(parse_args(&s(&["--alike", "--out", "o"])).is_err());
        assert!(parse_args(&s(&["--run-only", "--checked", "c"])).is_err());
        assert!(parse_args(&s(&["--checked"])).is_err());
        let a = parse_args(&s(&["--out", "o.tsv", "--checked", "c.txt"])).expect("full ledger");
        assert_eq!(a.checked.as_deref(), Some(Path::new("c.txt")));
        assert!(parse_args(&s(&["--alike", "--files", "a.scn"])).is_err());
    }

    #[test]
    fn parse_forced_picks_is_a_report_mode() {
        let a = parse_args(&s(&["--forced-picks", "--seeds", "2"])).expect("with seeds");
        assert!(a.forced_picks && a.seeds == Some(2) && !runs_mutants(&a));
        assert!(
            parse_args(&s(&["--seeds", "2"]))
                .expect("implies it")
                .forced_picks
        );
        assert!(parse_args(&s(&["--forced-picks", "--seeds"])).is_err());
        assert!(parse_args(&s(&["--forced-picks", "--run-only"])).is_err());
        assert!(parse_args(&s(&["--forced-picks", "--alike"])).is_err());
        assert!(parse_args(&s(&["--forced"])).is_err());
    }

    #[test]
    fn parse_mutant_needs_files() {
        let a =
            parse_args(&s(&["--mutant", "X", "--files", "a.scn"])).expect("--mutant with --files");
        assert_eq!(a.mutant.as_deref(), Some("X"));
        assert_eq!(a.files, s(&["a.scn"]));
        assert!(parse_args(&s(&["--mutant", "X"])).is_err());
        assert!(parse_args(&s(&["--mutant"])).is_err());
        assert!(parse_args(&s(&["--mutant", "X", "--run-only"])).is_err());
    }
}
