//! `gx-template`: runs relations over the tracked scenarios and prints one summary line each.
//!
//! Design: [16-scenarios.md](../../../docs/hld/16-scenarios.md) ("Templates and relations").
//!
//! ```sh
//! cargo run -p gx-scenario --bin gx-template -- --relations          # rotate and pad
//! cargo run -p gx-scenario --bin gx-template -- --relations rotate --out .spike/template-fail
//! cargo run -p gx-scenario --bin gx-template -- --all   # or --only NAME
//! ```
//!
//! A template prints `NAME: X of Y supported passed, Z unsupported, M misfits, F findings`.
//!
//! A scenario that passes unchanged is run again with every seat moved round (`rotate`: by 1,
//! and by 2 when it has four seats) or with one irrelevant card added (`pad`); the verdict must
//! not change. A failing case is written under `--out` (default `.spike/template-fail`) as an
//! ordinary `.scn`. Nothing generated is tracked and nothing feeds the ledger.
//!
//! Exit status 0 whatever the findings are, 2 on a usage error or a missing repo root.
//! Run it in a debug build or a release one: it runs no wrong engine.

gx_alloc::install!(root);

use gx_scenario::run::engine::Mutation;
use gx_scenario::run::{self, CoreEngine};
use gx_scenario::template::face::Corpus;
use gx_scenario::template::relate::{self, Relation};
use gx_scenario::template::{self, Case, SPECS, Spec, Verdict};
use gx_scenario::{dsl, ledger};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The relations to run and where failures go.
struct Args {
    relations: Vec<&'static str>,
    specs: Vec<&'static Spec>,
    out: Option<PathBuf>,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut a = Args {
        relations: Vec::new(),
        specs: Vec::new(),
        out: None,
    };
    let mut it = args.iter().peekable();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--relations" => {
                match it.peek().map(|s| s.as_str()) {
                    Some("rotate") => a.relations.push("rotate"),
                    Some("pad") => a.relations.push("pad"),
                    _ => {
                        a.relations.extend(["rotate", "pad"]);
                        continue;
                    }
                }
                it.next();
            }
            "--all" => a.specs.extend(SPECS),
            "--only" => {
                let n = it.next().ok_or("--only needs a template name")?;
                let spec = SPECS.iter().find(|s| s.name == n);
                a.specs
                    .push(spec.ok_or_else(|| format!("no template {n:?}"))?);
            }
            "--out" => a.out = Some(PathBuf::from(it.next().ok_or("--out needs a path")?)),
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    if a.relations.is_empty() && a.specs.is_empty() {
        return Err(
            "usage: gx-template [--relations [rotate|pad]] [--all | --only NAME] [--out DIR]"
                .into(),
        );
    }
    a.relations.dedup();
    a.specs.dedup_by_key(|s| s.name);
    Ok(a)
}

/// The counts of one relation.
#[derive(Default)]
struct Tally {
    passed: u32,
    runs: u32,
    findings: u32,
    misfits: u32,
    not_eligible: u32,
}

/// Runs `rel` on the scenario at `path` and adds the outcomes to `t`.
fn relate_file(name: &str, path: &Path, ctx: &Ctx, t: &mut Tally) {
    let Ok(text) = std::fs::read_to_string(path) else {
        t.not_eligible += 1;
        return;
    };
    let Ok(sc) = dsl::parse(&text) else {
        t.not_eligible += 1;
        return;
    };
    let rels: Vec<Relation> = match (name, sc.seats) {
        ("pad", _) => vec![Relation::Pad],
        (_, 4) => vec![Relation::Rotate(1), Relation::Rotate(2)],
        _ => vec![Relation::Rotate(1)],
    };
    let base = Case {
        template: name.to_string(),
        name: sc.name.clone(),
        text: text.clone(),
    };
    let unchanged = template::judge(&base, &ctx.pin, &mut CoreEngine::new());
    if unchanged != Verdict::Pass || relate::eligible(&sc, &text, rels[0]).is_err() {
        t.not_eligible += 1;
        return;
    }
    let shown = path.strip_prefix(&ctx.root).unwrap_or(path).display();
    for rel in rels {
        let moved = match rel {
            Relation::Rotate(by) => relate::rotate(&text, by),
            Relation::Pad => relate::pad(&text),
        };
        let case = Case {
            template: name.to_string(),
            name: format!("{}:{rel:?}", sc.name),
            text: moved,
        };
        t.runs += 1;
        match template::judge(&case, &ctx.pin, &mut CoreEngine::new()) {
            Verdict::Pass => t.passed += 1,
            Verdict::Finding(why) => {
                t.findings += 1;
                eprintln!("{name}: finding {shown} ({rel:?}): {why}");
                if let Err(e) = template::write_failure(&ctx.out, &case) {
                    eprintln!("gx-template: {}: {e}", ctx.out.display());
                }
            }
            Verdict::Misfit(why) | Verdict::Unsupported(why) => {
                t.misfits += 1;
                eprintln!("{name}: misfit {shown} ({rel:?}): {why}");
            }
        }
    }
}

/// What every run reads: the repo root, the CR pin and where failures go.
struct Ctx {
    root: PathBuf,
    pin: ledger::Pin,
    out: PathBuf,
}

/// Expands `spec`, judges every case on the real engine and prints the line.
fn run_template(spec: &Spec, corpus: &Corpus, ctx: &Ctx) {
    let ex = (spec.expand)(corpus);
    let verdicts = template::run_cases(&ex.cases, &ctx.pin, Mutation::None);
    let (mut passed, mut findings, mut misfits) = (0, 0, 0);
    for (case, v) in ex.cases.iter().zip(&verdicts) {
        match v {
            Verdict::Pass => passed += 1,
            Verdict::Finding(why) => {
                findings += 1;
                eprintln!("{}: finding {}: {why}", spec.name, case.name);
                if let Err(e) = template::write_failure(&ctx.out, case) {
                    eprintln!("gx-template: {}: {e}", ctx.out.display());
                }
            }
            Verdict::Misfit(why) | Verdict::Unsupported(why) => {
                misfits += 1;
                eprintln!("{}: misfit {}: {why}", spec.name, case.name);
            }
        }
    }
    println!(
        "{}: {passed} of {} supported passed, {} unsupported, {misfits} misfits, {findings} findings",
        spec.name,
        ex.cases.len(),
        ex.unsupported
    );
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args = match parse_args(&args) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("gx-template: {e}");
            return ExitCode::from(2);
        }
    };
    let Some(root) = ledger::root() else {
        eprintln!("gx-template: no repo root (tools/spike/cr-ids.txt) found");
        return ExitCode::from(2);
    };
    let pin = match std::fs::read_to_string(root.join("tools/spike/cr-ids.txt")) {
        Ok(t) => ledger::Pin::parse(&t),
        Err(e) => {
            eprintln!("gx-template: cr-ids: {e}");
            return ExitCode::from(2);
        }
    };
    let out = args
        .out
        .unwrap_or_else(|| root.join(".spike/template-fail"));
    let files = run::files(&root);
    let ctx = Ctx { root, pin, out };
    if !args.specs.is_empty() {
        match Corpus::open() {
            Ok(Some(corpus)) => {
                for spec in &args.specs {
                    run_template(spec, &corpus, &ctx);
                }
            }
            Ok(None) => {
                eprintln!("gx-template: no card data (.cards/oracle-grammar): templates skipped")
            }
            Err(e) => {
                eprintln!("gx-template: {e}");
                return ExitCode::from(2);
            }
        }
    }
    for name in &args.relations {
        let mut t = Tally::default();
        for path in &files {
            relate_file(name, path, &ctx, &mut t);
        }
        println!(
            "{name}: {} of {} passed, {} findings, {} misfits, {} not eligible",
            t.passed, t.runs, t.findings, t.misfits, t.not_eligible
        );
    }
    ExitCode::SUCCESS
}
