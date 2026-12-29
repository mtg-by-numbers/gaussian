//! `gx-template`: runs relations over the tracked scenarios and prints one summary line each.
//!
//! Design: [16-scenarios.md](../../../docs/hld/16-scenarios.md) ("Templates and relations").
//!
//! ```sh
//! cargo run -p gx-scenario --bin gx-template -- --relations          # rotate and pad
//! cargo run -p gx-scenario --bin gx-template -- --relations rotate --out .spike/template-fail
//! cargo run -p gx-scenario --bin gx-template -- --all   # or --only NAME
//! cargo run -p gx-scenario --bin gx-template -- --gaps --kills   # the next templates' order
//! ```
//!
//! A template prints `NAME: X of Y supported passed, Z unsupported, M misfits, F findings`.
//!
//! A scenario that passes unchanged is run again with every seat moved round (`rotate`: by 1,
//! and by 2 when it has four seats) or with one irrelevant card added (`pad`); the verdict must
//! not change. A failing case is written under `--out` (default `.spike/template-fail`) as an
//! ordinary `.scn`. Nothing generated is tracked and nothing feeds the ledger.
//!
//! `--gaps [--top N]` prints the uncovered pairs of effect families, most precon slots first
//! (`template::gaps`; precon lists from `$GX_DECKS_DIR/precons`, else
//! `~/.cache/gaussian/decks/precons`), and `--kills` the wrong engines each template's cases
//! kill and those no tracked scenario kills (`template::kills`).
//!
//! `--monitors` arms the rules monitors for every run and prints their `monitor` lines
//! ([00-invariants.md](../../../docs/hld/00-invariants.md), "Rules monitors").
//!
//! Exit status 0 whatever the findings are, 2 on a usage error or a missing repo root.
//! Run it in a debug build or a release one: only `--kills` runs wrong engines, and it needs a
//! debug build (`gx_state::mutant::LIVE`).

gx_alloc::install!(root);

use gx_scenario::run::engine::Mutation;
use gx_scenario::run::{self, CoreEngine};
use gx_scenario::template::face::Corpus;
use gx_scenario::template::relate::{self, Relation};
use gx_scenario::template::report;
use gx_scenario::template::{self, Case, Expansion, SPECS, Spec, Verdict};
use gx_scenario::{dsl, ledger, proof};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The relations to run and where failures go.
struct Args {
    relations: Vec<&'static str>,
    specs: Vec<&'static Spec>,
    out: Option<PathBuf>,
    /// `--gaps`: the top this many uncovered pairs.
    gaps: Option<usize>,
    kills: bool,
    /// `--proof`: the proof templates, every card each one reads.
    proof: Vec<&'static proof::Proof>,
    /// `--unread`: with `--proof`, plays nothing; a line per skipped card with the node the
    /// reader failed on.
    unread: bool,
    /// `--real`: no wrong engine and no wrong lowering plays them.
    real: bool,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut a = Args {
        relations: Vec::new(),
        specs: Vec::new(),
        out: None,
        gaps: None,
        kills: false,
        proof: Vec::new(),
        unread: false,
        real: false,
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
                if let Some(p) = proof::PROOFS.iter().find(|p| p.name == n) {
                    a.proof.push(p);
                    continue;
                }
                let spec = SPECS.iter().find(|s| s.name == n);
                a.specs
                    .push(spec.ok_or_else(|| format!("no template {n:?}"))?);
            }
            "--out" => a.out = Some(PathBuf::from(it.next().ok_or("--out needs a path")?)),
            "--gaps" => a.gaps = Some(a.gaps.unwrap_or(20)),
            "--top" => {
                let n = it.next().and_then(|n| n.parse().ok());
                a.gaps = Some(n.ok_or("--top needs a number")?);
            }
            "--kills" => a.kills = true,
            "--unread" => a.unread = true,
            "--real" => a.real = true,
            "--proof" => a.proof.extend(proof::PROOFS),
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    if a.relations.is_empty()
        && a.specs.is_empty()
        && a.gaps.is_none()
        && !a.kills
        && a.proof.is_empty()
    {
        return Err(
            "usage: gx-template [--relations [rotate|pad]] [--all | --only NAME] [--out DIR] [--gaps [--top N]] [--kills] [--proof [--real | --unread]]"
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

/// A line per template and skipped card: the reason and the node the reader failed on (`?` when
/// no read failed, or a reader that is not marked did).
fn list_unread(proofs: &[&proof::Proof], corpus: &Corpus) {
    let Some(stock) = proof::board::Stock::new(corpus) else {
        eprintln!("gx-template: the release lacks a card of the proof board");
        return;
    };
    for p in proofs {
        for (id, why, node) in proof::cases(p, corpus, &stock).nodes {
            println!("{}\t{id}\t{why}\t{node}", p.name);
        }
    }
}

/// Every card each proof template reads: one line per template, one per card that did not pass.
fn run_proofs(proofs: &[&proof::Proof], real: bool, corpus: &Corpus, ctx: &Ctx) {
    let Some(stock) = proof::board::Stock::new(corpus) else {
        eprintln!("gx-template: the release lacks a card of the proof board");
        return;
    };
    let mut history = Vec::new();
    for p in proofs {
        let made = proof::cases(p, corpus, &stock);
        made.skips()
            .iter()
            .for_each(|s| eprintln!("{}\t{s}", p.name));
        let cases = made.cases;
        let ends = proof::judge_all(&cases, &ctx.pin, Mutation::None);
        let [cards, blind] = proof::proved(&cases, &ends);
        let (mut passed, mut findings, mut misfits) = (0, 0, 0);
        for ((id, case), v) in cases.iter().zip(&ends) {
            let (word, why) = match v {
                Verdict::Pass => {
                    passed += 1;
                    continue;
                }
                Verdict::Finding(why) => ("finding", why.as_str()),
                Verdict::Misfit(why) | Verdict::Unsupported(why) => ("misfit", why.as_str()),
            };
            if word == "finding" {
                findings += 1;
            } else {
                misfits += 1;
            }
            eprintln!("{}\t{word}\t{id}\t{why}", p.name);
            if let Err(e) = template::write_failure(&ctx.out, &case.case) {
                eprintln!("gx-template: {}: {e}", ctx.out.display());
            }
        }
        println!(
            "{}: {} cards whose boards pass, {} left out as blind; {passed} of {} cases passed, {misfits} misfits, {findings} findings",
            p.name,
            cards.len(),
            blind.len(),
            cases.len()
        );
        let ids = |s: &BTreeSet<&str>| s.iter().copied().collect::<Vec<_>>().join(" ");
        eprintln!("{}\tproved: {}", p.name, ids(&cards));
        eprintln!("{}\tblind: {}", p.name, ids(&blind));
        if !real && report::LIVE {
            for c in proof::caught(p, &cases, &ctx.pin, 1) {
                let (n, of) = (c.must - c.unseen.len(), c.must);
                println!(
                    "{}: {} fails {n} of the {of} that must show it",
                    p.name, c.wrong
                );
                eprintln!(
                    "{}\tunseen under {}: {}",
                    p.name,
                    c.wrong,
                    c.unseen.join(" ")
                );
            }
        }
        history.push((cases, ends));
    }
    let slices: Vec<_> = history
        .iter()
        .map(|(c, v)| (c.as_slice(), v.as_slice()))
        .collect();
    let total = proof::counts(corpus, &slices);
    println!(
        "proof-total: {} cards with a passing board for >=1 ability; {} for every ability; {} apart for every ability (one-sided if/may/any-of)",
        total.some, total.every, total.every_one_sided
    );
    for (w, n) in &total.unclaimed {
        println!("clause not checked: {w}: {n} cards");
    }
}

/// Runs what reads the release: the named templates, then `--gaps` and `--kills` over every
/// template's cases. Without card data it says so and runs none.
fn run_corpus(args: &Args, files: &[PathBuf], ctx: &Ctx) -> Result<(), String> {
    let Some(corpus) = Corpus::open()? else {
        eprintln!("gx-template: no card data (.cards/oracle-grammar): templates skipped");
        return Ok(());
    };
    for spec in &args.specs {
        run_template(spec, &corpus, ctx);
    }
    if !args.proof.is_empty() {
        if args.unread {
            list_unread(&args.proof, &corpus);
        } else {
            run_proofs(&args.proof, args.real, &corpus, ctx);
        }
    }
    if args.gaps.is_none() && !args.kills {
        return Ok(());
    }
    let expanded: Vec<(&Spec, Expansion)> =
        SPECS.iter().map(|s| (s, (s.expand)(&corpus))).collect();
    if let Some(top) = args.gaps {
        print!("{}", report::gaps(&corpus, files, &expanded, top));
    }
    if args.kills {
        print!("{}", report::kills(&ctx.root, &ctx.pin, &expanded));
    }
    Ok(())
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // `--monitors`: every case and relation run is armed (`run::monitors`), a report.
    let monitors = args.iter().any(|a| a == "--monitors");
    args.retain(|a| a != "--monitors");
    run::monitors::watch(monitors);
    let code = run_args(&args);
    if monitors {
        let found = run::monitors::found();
        for f in &found {
            println!("{}", f.line());
        }
        let runs = run::monitors::runs();
        eprintln!(
            "monitors: {} findings in {} runs",
            found.len(),
            runs.values().sum::<u32>()
        );
    }
    code
}

fn run_args(args: &[String]) -> ExitCode {
    let args = match parse_args(args) {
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
        .clone()
        .unwrap_or_else(|| root.join(".spike/template-fail"));
    let files = run::files(&root);
    let ctx = Ctx { root, pin, out };
    if args.kills && !report::LIVE {
        eprintln!("gx-template: --kills runs wrong engines; run it in a debug build");
        return ExitCode::from(2);
    }
    if (!args.specs.is_empty() || args.gaps.is_some() || args.kills || !args.proof.is_empty())
        && let Err(e) = run_corpus(&args, &files, &ctx)
    {
        eprintln!("gx-template: {e}");
        return ExitCode::from(2);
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
