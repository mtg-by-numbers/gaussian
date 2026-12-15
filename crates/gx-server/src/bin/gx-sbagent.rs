//! `gx-sbagent`: SpellBench v2 NDJSON stdin/stdout Agent Role binary (28 §4).

#![forbid(unsafe_code)]

gx_alloc::install!(root);

use std::{io, process::ExitCode};

use gx_server::sbagent::policy::{First, Heuristic, Random};
use gx_server::sbagent::{Agent, AgentConfig};
use gx_server::shadow::{ShadowCatalog, ShadowConfig, ShadowPolicy};

const USAGE: &str = "Usage: gx-sbagent [--policy first|random|heuristic|hbot] [--seed N] [--name STR] [--version STR] [--no-echo] [--stats] [-h|--help] [-V|--version]";
const VER: &str = env!("CARGO_PKG_VERSION");

fn print_ok(s: &str) -> Result<(), String> {
    println!("{s}");
    Ok(())
}

fn run() -> Result<(), String> {
    let (mut cfg, mut mode, mut seed) = (AgentConfig::default(), "heuristic".to_owned(), 0u64);
    let mut it = std::env::args().skip(1).peekable();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => return print_ok(USAGE),
            "--version" if it.peek().is_some_and(|v| !v.starts_with('-')) => {
                cfg.version = it.next().unwrap_or_default();
            }
            "-V" | "--version" => return print_ok(&format!("gx-sbagent {VER} (spellbench/v2)")),
            "--policy" => mode = it.next().ok_or("missing --policy")?,
            "--seed" => {
                let v = it.next().ok_or("missing --seed")?;
                seed = v.parse().map_err(|_| "bad --seed")?;
            }
            "--name" => cfg.name = it.next().ok_or("missing --name")?,
            "--no-echo" => cfg.echo = false,
            "--stats" => cfg.stats = true,
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    let (i, o) = (io::stdin().lock(), io::stdout().lock());
    let res = match mode.as_str() {
        "first" => Agent::new(cfg, First).serve_lines(i, o),
        "random" => Agent::new(cfg, Random::new(seed)).serve_lines(i, o),
        "heuristic" => Agent::new(cfg, Heuristic::default()).serve_lines(i, o),
        "hbot" => {
            let cat = ShadowCatalog::load_real()?;
            let scfg = ShadowConfig {
                seed,
                verbose_stats: cfg.stats,
            };
            Agent::new(cfg, ShadowPolicy::new_hbot(scfg, cat)).serve_lines(i, o)
        }
        other => return Err(format!("unknown policy: {other}")),
    };
    if let Err(e) = res
        && e.kind() != io::ErrorKind::BrokenPipe
    {
        return Err(format!("io error: {e}"));
    }
    Ok(())
}

fn main() -> ExitCode {
    if let Err(e) = run() {
        eprintln!("gx-sbagent: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
