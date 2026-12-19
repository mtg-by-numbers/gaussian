//! `gx-sbagent`: SpellBench v2 NDJSON stdin/stdout Agent Role binary (28 §4).

#![forbid(unsafe_code)]

gx_alloc::install!(root);

use std::{fs, io, path::PathBuf, process::ExitCode, sync::Arc};

use gx_encode::facts::CardLib;

use gx_server::sbagent::policy::{First, Heuristic, Random};
use gx_server::sbagent::{Agent, AgentConfig};
use gx_server::shadow::{
    LeafMode, Prior, SearchConfig, ShadowCatalog, ShadowConfig, ShadowPolicy,
    parse_deck_catalog_json,
};

const USAGE: &str = "Usage: gx-sbagent [--policy first|random|heuristic|hbot|search] [--seed N] [--name STR] [--version STR] [--no-echo] [--stats] [--net PATH] [--cardlib PATH] [--sims N] [--decision-ms MS] [--min-sims N] [--determinizations N] [--leaf-mode pure|mix|played] [--net-weight W] [--prior net|uniform] [--no-stop-early] [--no-choice-search] [--no-belief-redeal] [--deck-catalog PATH] [-h|--help] [-V|--version]  (also reads GX_CARDLIB)";
const VER: &str = env!("CARGO_PKG_VERSION");

fn print_ok(s: &str) -> Result<(), String> {
    println!("{s}");
    Ok(())
}

fn next_arg(it: &mut impl Iterator<Item = String>, f: &str) -> Result<String, String> {
    it.next().ok_or_else(|| format!("missing {f}"))
}

fn parse_arg<T: core::str::FromStr>(
    it: &mut impl Iterator<Item = String>,
    f: &str,
) -> Result<T, String> {
    next_arg(it, f)?.parse().map_err(|_| format!("bad {f}"))
}

fn parse_pos_u32(it: &mut impl Iterator<Item = String>, f: &str) -> Result<u32, String> {
    let v: u32 = parse_arg(it, f)?;
    (v >= 1).then_some(v).ok_or_else(|| format!("bad {f}"))
}

fn build_shadow_cfg(
    seed: u64,
    verbose_stats: bool,
    belief_redeal: bool,
    deck_catalog_path: Option<PathBuf>,
    cardlib_path: Option<PathBuf>,
) -> Result<ShadowConfig, String> {
    let deck_catalog = match deck_catalog_path {
        Some(p) => {
            let bytes = fs::read(&p).map_err(|e| format!("read --deck-catalog: {e}"))?;
            parse_deck_catalog_json(&bytes)?
        }
        None => Vec::new(),
    };
    let cardlib = cardlib_path
        .map(|p| CardLib::load_file(&p).map_err(|e| format!("--cardlib {e}")))
        .transpose()?
        .map(Arc::new);
    Ok(ShadowConfig {
        seed,
        verbose_stats,
        belief_redeal,
        deck_catalog,
        cardlib,
        ..ShadowConfig::default()
    })
}

fn run() -> Result<(), String> {
    let (mut cfg, mut mode, mut seed) = (AgentConfig::default(), "heuristic".to_owned(), 0u64);
    let mut sc = SearchConfig::default();
    let mut belief_redeal = true;
    let mut deck_catalog_path: Option<PathBuf> = None;
    let mut cardlib_path: Option<PathBuf> = None;
    let mut it = std::env::args().skip(1).peekable();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => return print_ok(USAGE),
            "--version" if it.peek().is_some_and(|v| !v.starts_with('-')) => {
                cfg.version = it.next().unwrap_or_default();
            }
            "-V" | "--version" => return print_ok(&format!("gx-sbagent {VER} (spellbench/v2)")),
            "--policy" => mode = next_arg(&mut it, "--policy")?,
            "--seed" => seed = parse_arg(&mut it, "--seed")?,
            "--name" => cfg.name = next_arg(&mut it, "--name")?,
            "--no-echo" => cfg.echo = false,
            "--stats" => cfg.stats = true,
            "--net" => sc.net_path = Some(PathBuf::from(next_arg(&mut it, "--net")?)),
            "--cardlib" => cardlib_path = Some(PathBuf::from(next_arg(&mut it, "--cardlib")?)),
            "--sims" => sc.sims = parse_arg(&mut it, "--sims")?,
            "--decision-ms" => sc.decision_ms = parse_arg(&mut it, "--decision-ms")?,
            "--min-sims" => sc.min_sims = parse_arg(&mut it, "--min-sims")?,
            "--determinizations" | "--dets" => sc.determinizations = parse_pos_u32(&mut it, &arg)?,
            "--leaf-mode" => {
                sc.leaf_mode = Some(LeafMode::parse(&next_arg(&mut it, "--leaf-mode")?)?)
            }
            "--net-weight" => sc.net_weight = Some(parse_arg(&mut it, "--net-weight")?),
            "--prior" => {
                let s = next_arg(&mut it, "--prior")?;
                sc.prior = Some(Prior::of(&s).ok_or_else(|| format!("bad --prior: {s}"))?);
            }
            "--no-stop-early" => sc.stop_early = false,
            "--no-choice-search" => sc.choice_search = false,
            "--choice-search" => sc.choice_search = true,
            "--no-belief-redeal" => belief_redeal = false,
            "--belief-redeal" => belief_redeal = true,
            "--deck-catalog" => {
                deck_catalog_path = Some(PathBuf::from(next_arg(&mut it, "--deck-catalog")?));
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    let scfg = build_shadow_cfg(
        seed,
        cfg.stats,
        belief_redeal,
        deck_catalog_path,
        cardlib_path,
    )?;
    sc.cardlib = scfg.cardlib.clone();
    let (i, o) = (io::stdin().lock(), io::stdout().lock());
    let res = match mode.as_str() {
        "first" => Agent::new(cfg, First).serve_lines(i, o),
        "random" => Agent::new(cfg, Random::new(seed)).serve_lines(i, o),
        "heuristic" => Agent::new(cfg, Heuristic::default()).serve_lines(i, o),
        "hbot" => Agent::new(
            cfg,
            ShadowPolicy::new_hbot(scfg, ShadowCatalog::load_real()?),
        )
        .serve_lines(i, o),
        "search" => {
            let pol = ShadowPolicy::new_search(scfg, ShadowCatalog::load_real()?, sc)?;
            Agent::new(cfg, pol).serve_lines(i, o)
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
