//! `gx-ledger`: runs every scenario on gaussian's [`run::CoreEngine`] and writes the CR ledger.
//!
//! Design: [16-scenarios.md](../../../docs/hld/16-scenarios.md) (Data: the report).
//!
//! ```sh
//! cargo run -p gx-scenario --bin gx-ledger                # writes .spike/ledger.tsv
//! .bin/bazelisk run //crates/gx-scenario:gx_ledger          # the same through Bazel
//! cargo run -p gx-scenario --bin gx-ledger -- --tickets .spike/tickets
//! cargo run -p gx-scenario --bin gx-ledger -- --affected crates/gx-core/src/control/sba.rs
//! ```
//!
//! Exit status 1 when a scenario is invalid or fails, or a rule map has a problem.
//! Diagnostics go to stderr; stdout carries the summary, or with `--affected`
//! only the affected scenario paths.

gx_alloc::install!();

use gx_scenario::{ledger, run};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The command line.
#[derive(Default)]
struct Args {
    out: Option<PathBuf>,
    tickets: Option<PathBuf>,
    affected: Vec<String>,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut a = Args::default();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--out" => a.out = Some(PathBuf::from(it.next().ok_or("--out needs a path")?)),
            "--tickets" => {
                a.tickets = Some(PathBuf::from(it.next().ok_or("--tickets needs a path")?));
            }
            "--affected" => {
                a.affected.extend(it.by_ref().cloned());
            }
            other => return Err(format!("unknown argument {other:?}")),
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

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args = match parse_args(&args) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("gx-ledger: {e}");
            return ExitCode::from(2);
        }
    };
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
    let files = run::files(&root);
    // `--affected` reads citations only: the dry engine runs nothing, so the
    // selection costs no engine run (16 "Affected scenarios"; REVIEW-228 F7).
    if !args.affected.is_empty() {
        let results: Vec<run::RunResult> = files
            .iter()
            .map(|p| run::run_file(&root, p, &inputs.pin, &mut run::DryEngine))
            .collect();
        let bad = inputs.problems.len() + report(&results);
        let changed: Vec<&str> = args.affected.iter().map(String::as_str).collect();
        for s in ledger::affected(&inputs.homes, &results, &changed) {
            println!("{s}");
        }
        return status(bad);
    }
    let results: Vec<run::RunResult> = files
        .iter()
        .map(|p| run::run_file(&root, p, &inputs.pin, &mut run::CoreEngine::new()))
        .collect();
    let bad = inputs.problems.len() + report(&results);
    // Only the ids a mutation proves on an expectation count toward
    // `follows` (REVIEW-228 F4, #807).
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
    let out = args.out.unwrap_or_else(|| root.join(".spike/ledger.tsv"));
    if let Err(e) = write(&out, args.tickets.as_deref(), &rows) {
        eprintln!("gx-ledger: {e}");
        return ExitCode::from(2);
    }
    println!("{} scenarios; {}", results.len(), ledger::summary(&rows));
    println!("wrote {}", out.display());
    status(bad)
}
