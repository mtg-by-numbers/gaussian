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
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out: Option<PathBuf> = None;
    let mut tickets: Option<PathBuf> = None;
    let mut affected: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" if i + 1 < args.len() => {
                out = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            "--tickets" if i + 1 < args.len() => {
                tickets = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            "--affected" => {
                affected.extend(args[i + 1..].iter().cloned());
                break;
            }
            a => {
                eprintln!("gx-ledger: unknown argument {a:?}");
                return ExitCode::from(2);
            }
        }
        i += 1;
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
    let mut bad = inputs.problems.len();
    for p in &inputs.problems {
        eprintln!("rule map: {p}");
    }
    let results: Vec<run::RunResult> = run::files(&root)
        .iter()
        .map(|p| run::run_file(&root, p, &inputs.pin, &mut run::CoreEngine::new()))
        .collect();
    for r in &results {
        if let run::Outcome::NotImpl(ps) = &r.outcome {
            for p in ps {
                // stderr: `--affected` keeps stdout to the path list (16 "Affected scenarios").
                eprintln!("{}: not-impl at {p}", r.path);
            }
        }
        if let run::Outcome::Invalid(ps) | run::Outcome::Fail(ps) = &r.outcome {
            bad += 1;
            for p in ps {
                eprintln!("{}: {p}", r.path);
            }
        }
    }
    if !affected.is_empty() {
        let changed: Vec<&str> = affected.iter().map(String::as_str).collect();
        for s in ledger::affected(&inputs.homes, &results, &changed) {
            println!("{s}");
        }
        return if bad == 0 {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    let rows = ledger::derive(&inputs.pin, &inputs.homes, &inputs.multi, &results);
    let out = out.unwrap_or_else(|| root.join(".spike/ledger.tsv"));
    if let Some(dir) = out.parent()
        && let Err(e) = std::fs::create_dir_all(dir)
    {
        eprintln!("gx-ledger: {}: {e}", dir.display());
        return ExitCode::from(2);
    }
    if let Err(e) = std::fs::write(&out, ledger::tsv(&rows)) {
        eprintln!("gx-ledger: {}: {e}", out.display());
        return ExitCode::from(2);
    }
    if let Some(dir) = tickets {
        if let Err(e) = std::fs::create_dir_all(&dir) {
            eprintln!("gx-ledger: {}: {e}", dir.display());
            return ExitCode::from(2);
        }
        for r in &rows {
            if let Some(t) = ledger::ticket(r)
                && let Err(e) = std::fs::write(dir.join(format!("{}.md", r.id)), t)
            {
                eprintln!("gx-ledger: {e}");
                return ExitCode::from(2);
            }
        }
    }
    println!("{} scenarios; {}", results.len(), ledger::summary(&rows));
    println!("wrote {}", out.display());
    if bad == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
