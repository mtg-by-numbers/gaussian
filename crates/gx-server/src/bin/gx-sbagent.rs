//! `gx-sbagent`: SpellBench v2 NDJSON stdin/stdout Agent Role binary (28 §4).

#![forbid(unsafe_code)]

gx_alloc::install!(root);

use std::{fs, io, path::PathBuf, process::ExitCode, sync::Arc};

use gx_encode::facts::CardLib;

use gx_server::sbagent::policy::{First, Heuristic, Random};
use gx_server::sbagent::{Agent, AgentConfig};
use gx_server::shadow::{
    LeafMode, Prior, SearchConfig, ShadowCatalog, ShadowConfig, ShadowPolicy, parse_cand_order,
    parse_deck_catalog_json,
};

const USAGE: &str = "Usage: gx-sbagent [--policy first|random|heuristic|hbot|search] [--seed N] [--name STR] [--version STR] [--no-echo] [--stats] [--net PATH] [--cardlib PATH] [--sims N] [--decision-ms MS] [--min-sims N] [--determinizations N] [--cpuct U32] [--fpu U32] [--cand-order key|rank|side|net] [--hold-world] [--tt] [--urgency U32] [--leaf-mode pure|mix|played] [--net-weight W] [--prior net|uniform] [--no-stop-early] [--no-choice-search] [--no-belief-redeal] [--deck-catalog PATH] [-h|--help] [-V|--version]  (also reads GX_CARDLIB)";
const VER: &str = env!("CARGO_PKG_VERSION");

struct Cli {
    cfg: AgentConfig,
    mode: String,
    seed: u64,
    sc: SearchConfig,
    belief_redeal: bool,
    deck_catalog_path: Option<PathBuf>,
    cardlib_path: Option<PathBuf>,
}

enum CliAction {
    Help,
    Version,
    Run(Box<Cli>),
}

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

fn parse_cli(args: impl IntoIterator<Item = String>) -> Result<CliAction, String> {
    let mut cli = Cli {
        cfg: AgentConfig::default(),
        mode: "heuristic".to_owned(),
        seed: 0,
        sc: SearchConfig::default(),
        belief_redeal: true,
        deck_catalog_path: None,
        cardlib_path: None,
    };
    let mut it = args.into_iter().peekable();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(CliAction::Help),
            "--version" if it.peek().is_some_and(|v| !v.starts_with('-')) => {
                cli.cfg.version = it.next().unwrap_or_default();
            }
            "-V" | "--version" => return Ok(CliAction::Version),
            "--policy" => cli.mode = next_arg(&mut it, "--policy")?,
            "--seed" => cli.seed = parse_arg(&mut it, "--seed")?,
            "--name" => cli.cfg.name = next_arg(&mut it, "--name")?,
            "--no-echo" => cli.cfg.echo = false,
            "--stats" => cli.cfg.stats = true,
            "--net" => cli.sc.net_path = Some(PathBuf::from(next_arg(&mut it, "--net")?)),
            "--cardlib" => cli.cardlib_path = Some(PathBuf::from(next_arg(&mut it, "--cardlib")?)),
            "--sims" => cli.sc.sims = parse_arg(&mut it, "--sims")?,
            "--decision-ms" => cli.sc.decision_ms = parse_arg(&mut it, "--decision-ms")?,
            "--min-sims" => cli.sc.min_sims = parse_arg(&mut it, "--min-sims")?,
            "--determinizations" | "--dets" => {
                cli.sc.determinizations = parse_pos_u32(&mut it, &arg)?;
            }
            "--cpuct" => cli.sc.cpuct = Some(parse_arg(&mut it, "--cpuct")?),
            "--fpu" => cli.sc.fpu = Some(parse_arg(&mut it, "--fpu")?),
            "--cand-order" => {
                cli.sc.cand_order = Some(parse_cand_order(&next_arg(&mut it, "--cand-order")?)?);
            }
            "--hold-world" => cli.sc.hold_world = true,
            "--tt" => cli.sc.tt = true,
            "--urgency" => cli.sc.urgency = Some(parse_arg(&mut it, "--urgency")?),
            "--leaf-mode" => {
                cli.sc.leaf_mode = Some(LeafMode::parse(&next_arg(&mut it, "--leaf-mode")?)?);
            }
            "--net-weight" => cli.sc.net_weight = Some(parse_arg(&mut it, "--net-weight")?),
            "--prior" => {
                let s = next_arg(&mut it, "--prior")?;
                cli.sc.prior = Some(Prior::of(&s).ok_or_else(|| format!("bad --prior: {s}"))?);
            }
            "--no-stop-early" => cli.sc.stop_early = false,
            "--no-choice-search" => cli.sc.choice_search = false,
            "--choice-search" => cli.sc.choice_search = true,
            "--no-belief-redeal" => cli.belief_redeal = false,
            "--belief-redeal" => cli.belief_redeal = true,
            "--deck-catalog" => {
                cli.deck_catalog_path = Some(PathBuf::from(next_arg(&mut it, "--deck-catalog")?));
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(CliAction::Run(Box::new(cli)))
}

fn run() -> Result<(), String> {
    let mut cli = match parse_cli(std::env::args().skip(1))? {
        CliAction::Help => return print_ok(USAGE),
        CliAction::Version => return print_ok(&format!("gx-sbagent {VER} (spellbench/v2)")),
        CliAction::Run(cli) => *cli,
    };
    let scfg = build_shadow_cfg(
        cli.seed,
        cli.cfg.stats,
        cli.belief_redeal,
        cli.deck_catalog_path,
        cli.cardlib_path,
    )?;
    cli.sc.cardlib = scfg.cardlib.clone();
    let (i, o) = (io::stdin().lock(), io::stdout().lock());
    let res = match cli.mode.as_str() {
        "first" => Agent::new(cli.cfg, First).serve_lines(i, o),
        "random" => Agent::new(cli.cfg, Random::new(cli.seed)).serve_lines(i, o),
        "heuristic" => Agent::new(cli.cfg, Heuristic::default()).serve_lines(i, o),
        "hbot" => Agent::new(
            cli.cfg,
            ShadowPolicy::new_hbot(scfg, ShadowCatalog::load_real()?),
        )
        .serve_lines(i, o),
        "search" => {
            let pol = ShadowPolicy::new_search(scfg, ShadowCatalog::load_real()?, cli.sc)?;
            Agent::new(cli.cfg, pol).serve_lines(i, o)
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

#[cfg(test)]
mod tests {
    use super::*;
    use gx_server::shadow::CandOrder;

    fn parse(args: &[&str]) -> Result<Cli, String> {
        match parse_cli(args.iter().map(|s| (*s).to_owned()))? {
            CliAction::Run(cli) => Ok(*cli),
            CliAction::Help | CliAction::Version => Err("unexpected help/version".into()),
        }
    }

    #[test]
    fn cli_defaults_keep_new_search_knobs_off() {
        let cli = parse(&["--policy", "search"]).unwrap();
        assert_eq!(cli.sc.cpuct, None);
        assert_eq!(cli.sc.fpu, None);
        assert_eq!(cli.sc.cand_order, None);
        assert!(!cli.sc.hold_world);
        assert!(!cli.sc.tt);
        assert_eq!(cli.sc.urgency, None);
    }

    #[test]
    fn cli_parses_all_new_search_flags() {
        let cli = parse(&[
            "--policy",
            "search",
            "--cpuct",
            "32768",
            "--fpu",
            "16384",
            "--cand-order",
            "net",
            "--hold-world",
            "--tt",
            "--urgency",
            "4096",
        ])
        .unwrap();
        assert_eq!(cli.sc.cpuct, Some(32768));
        assert_eq!(cli.sc.fpu, Some(16384));
        assert_eq!(cli.sc.cand_order, Some(CandOrder::Net));
        assert!(cli.sc.hold_world);
        assert!(cli.sc.tt);
        assert_eq!(cli.sc.urgency, Some(4096));

        for (raw, want) in [
            ("key", CandOrder::Key),
            ("rank", CandOrder::Rank),
            ("side", CandOrder::Side),
            ("net", CandOrder::Net),
        ] {
            let c = parse(&["--cand-order", raw]).unwrap();
            assert_eq!(c.sc.cand_order, Some(want));
        }
        assert!(parse(&["--cand-order", "bogus"]).is_err());
        assert!(parse(&["--cpuct", "not-a-num"]).is_err());
        assert!(parse(&["--fpu", "-1"]).is_err());
        assert!(parse(&["--urgency"]).is_err());
    }
}
