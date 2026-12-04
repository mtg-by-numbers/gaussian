//! `tt_rate`: the transposition table's calibration (experiment X1b, report
//! only).
//!
//! SRCH-X1a adds `Config::tt` (off by default) and `Searcher::tt_reserve`.
//! Before any strength run the two arms need one instruction budget, so this
//! example measures, per searched decision of the tree tests' four-seat
//! Commander roots: the table's probes and hits (and the hit rate `h`), the
//! cycles and the full-table probes, the depth reached and the nodes with the
//! switch off and on, and whether the chosen move changed. A summary per
//! budget `S` gives the mean `h`, the mean depth of each arm and the share of
//! roots whose choice changed.
//!
//! The instruction cost of the switch is a Callgrind difference between
//! `--mode off` and `--mode on` at two `--roots` counts, so the fixture's
//! set-up cancels:
//!
//! ```text
//! valgrind --tool=callgrind --cache-sim=no \
//!     target/release/examples/tt_rate --mode off --sims 400 --roots 8
//! ```
//!
//! `Ir_off(S) = (Ir_off(16) - Ir_off(8)) / 8` per searched decision, and the
//! equal-budget count for the strength lane is
//! `S_on = round(S x Ir_off(S) / Ir_on(S))`.
//!
//! The roots are the tree tests' fixture (`tests/tree/roots.rs`), rebuilt
//! here through `#[path]`: eight positions from play plus the attack and the
//! target roots. `--roots N` cycles them when `N` exceeds the fixture (the
//! Callgrind runs do), and `--roots 0` is every fixture root. A root that is
//! not searched (a declaration's later decision, or a root with fewer than two
//! candidates) is skipped: the report is per searched decision. Runs read no
//! clock, and the only allocation is the table, reserved before the loop.

gx_alloc::install!();

#[allow(dead_code)]
#[path = "../tests/tree/roots.rs"]
mod roots;

use std::process::ExitCode;

use gx_search::sim::{Config, Never, Root, SearchCtx};
use gx_search::tree::{Outcome, Searcher};

/// The tree tests' decision seed.
const SEED: u64 = 0x5eed_12b2;
/// The table the `on` arm reserves (as in `tests/tree/tt.rs`).
const TT_ENTRIES: u32 = 4096;

/// Which arm to run: the Callgrind runs take one each, the report both.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Off,
    On,
    Both,
}

struct Args {
    sims: Vec<u32>,
    mode: Mode,
    seed: u64,
    /// Searched decisions to run; `0` is every fixture root.
    roots: usize,
}

impl Args {
    fn parse() -> Result<Self, String> {
        let mut a = Args {
            sims: vec![100, 400],
            mode: Mode::Both,
            seed: SEED,
            roots: 0,
        };
        let mut it = std::env::args().skip(1);
        while let Some(flag) = it.next() {
            match flag.as_str() {
                "--sims" => {
                    let v = it.next().ok_or("--sims needs a list")?;
                    let mut sims = Vec::new();
                    for p in v.split(',') {
                        let s = p
                            .trim()
                            .parse::<u32>()
                            .map_err(|_| format!("--sims: {p:?} is not a count"))?;
                        if s == 0 {
                            return Err("--sims: a zero budget".into());
                        }
                        sims.push(s);
                    }
                    if sims.is_empty() {
                        return Err("--sims: an empty list".into());
                    }
                    a.sims = sims;
                }
                "--mode" => {
                    a.mode = match it.next().as_deref() {
                        Some("off") => Mode::Off,
                        Some("on") => Mode::On,
                        Some("both") => Mode::Both,
                        other => return Err(format!("--mode: {other:?} (off|on|both)")),
                    };
                }
                "--seed" => {
                    let v = it.next().ok_or("--seed needs a number")?;
                    a.seed = parse_num(&v).ok_or_else(|| format!("--seed: {v:?}"))?;
                }
                "--roots" => {
                    let v = it.next().ok_or("--roots needs a count")?;
                    a.roots = v
                        .parse()
                        .map_err(|_| format!("--roots: {v:?} is not a count"))?;
                }
                other => return Err(format!("unknown flag {other:?}")),
            }
        }
        Ok(a)
    }
}

/// A decimal or `0x` hexadecimal count.
fn parse_num(s: &str) -> Option<u64> {
    let s = s.trim();
    match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(hex) => u64::from_str_radix(hex, 16).ok(),
        None => s.parse().ok(),
    }
}

/// One (root, budget) row: the arm it ran, when it ran it.
struct Row {
    label: String,
    off: Option<Outcome>,
    on: Option<Outcome>,
}

impl Row {
    /// The hit rate of the `on` arm, or `None` when it did not run or probed
    /// nothing.
    fn hit_rate(&self) -> Option<f64> {
        let o = self.on?;
        (o.tt_probes > 0).then(|| f64::from(o.tt_hits) / f64::from(o.tt_probes))
    }

    /// Whether the two arms chose differently; `None` unless both ran.
    fn changed(&self) -> Option<bool> {
        Some(self.off?.choice != self.on?.choice)
    }
}

fn main() -> ExitCode {
    let args = match Args::parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("tt_rate: {e}");
            eprintln!(
                "usage: tt_rate [--sims 100,400] [--mode off|on|both] [--seed N] [--roots N]"
            );
            return ExitCode::from(2);
        }
    };
    let Some(fx) = roots::build() else {
        return ExitCode::SUCCESS;
    };
    let all: Vec<&roots::Root> = fx.all().collect();
    assert!(!all.is_empty(), "no fixture root");

    let mut off = Searcher::new(fx.program());
    let mut on = Searcher::new(fx.program());
    // Reserved before the loop, so no run allocates it.
    on.tt_reserve(TT_ENTRIES);

    println!("tt_rate: seed {:#x} roots {}", args.seed, args.roots);
    for &sims in &args.sims {
        let cfg_off = Config {
            sims,
            tt: false,
            ..Config::DEFAULT
        };
        let cfg_on = Config {
            sims,
            tt: true,
            ..Config::DEFAULT
        };
        report(&args, &fx, &all, &mut off, &mut on, sims, &cfg_off, &cfg_on);
    }
    ExitCode::SUCCESS
}

/// Runs one budget over the roots and prints its rows and summary.
#[allow(clippy::too_many_arguments)]
fn report(
    args: &Args,
    fx: &roots::Fixture,
    all: &[&roots::Root],
    off: &mut Searcher<'_>,
    on: &mut Searcher<'_>,
    sims: u32,
    cfg_off: &Config,
    cfg_on: &Config,
) {
    let wanted = if args.roots == 0 {
        all.len()
    } else {
        args.roots
    };
    let mut rows: Vec<Row> = Vec::new();
    // A fixture of `all.len()` searched roots needs one pass; cycling the
    // roots for `--roots 16` needs more. Cap the walk so an unsearchable
    // fixture fails the assertion instead of hanging.
    let limit = all.len().max(wanted) * 4 + 8;
    let mut at = 0usize;
    while rows.len() < wanted && at < limit {
        let r = all[at % all.len()];
        at += 1;
        let o = (args.mode != Mode::On).then(|| run(off, fx, r, args.seed, cfg_off));
        let n = (args.mode != Mode::Off).then(|| run(on, fx, r, args.seed, cfg_on));
        let searched = o.or(n).is_some_and(|x| x.searched);
        if !searched {
            continue;
        }
        rows.push(Row {
            label: r.label.clone(),
            off: o,
            on: n,
        });
    }
    let roots_run = rows.len();
    assert!(roots_run > 0, "no fixture root");
    print_rows(sims, &rows);
    print_summary(sims, &rows);
}

/// One search of `r` under `cfg`.
fn run(
    s: &mut Searcher<'_>,
    fx: &roots::Fixture,
    r: &roots::Root,
    seed: u64,
    cfg: &Config,
) -> Outcome {
    let root = Root::new(&r.g, &r.d, fx.program(), r.dec, &r.codes);
    s.run(&root, &SearchCtx { seed }, cfg, &mut Never)
}

fn print_rows(sims: u32, rows: &[Row]) {
    println!();
    println!("S={sims}");
    println!(
        "{:>3}  {:<18} {:>8} {:>7} {:>7} {:>7} {:>5} {:>6} {:>6} {:>6} {:>6} {:>3}",
        "#",
        "root",
        "probes",
        "hits",
        "h",
        "cycles",
        "full",
        "d_off",
        "d_on",
        "n_off",
        "n_on",
        "ch"
    );
    for (i, row) in rows.iter().enumerate() {
        println!(
            "{:>3}  {:<18} {:>8} {:>7} {:>7} {:>7} {:>5} {:>6} {:>6} {:>6} {:>6} {:>3}",
            i,
            row.label,
            row.on
                .map_or_else(|| "-".to_string(), |o| o.tt_probes.to_string()),
            row.on
                .map_or_else(|| "-".to_string(), |o| o.tt_hits.to_string()),
            row.hit_rate()
                .map_or_else(|| "-".to_string(), |h| format!("{h:.4}")),
            row.on
                .map_or_else(|| "-".to_string(), |o| o.tt_cycles.to_string()),
            row.on
                .map_or_else(|| "-".to_string(), |o| o.tt_full.to_string()),
            row.off
                .map_or_else(|| "-".to_string(), |o| o.max_depth.to_string()),
            row.on
                .map_or_else(|| "-".to_string(), |o| o.max_depth.to_string()),
            row.off
                .map_or_else(|| "-".to_string(), |o| o.nodes.to_string()),
            row.on
                .map_or_else(|| "-".to_string(), |o| o.nodes.to_string()),
            row.changed()
                .map_or_else(|| "-".to_string(), |c| u8::from(c).to_string()),
        );
    }
}

fn print_summary(sims: u32, rows: &[Row]) {
    let rates: Vec<f64> = rows.iter().filter_map(Row::hit_rate).collect();
    let mean_h = (!rates.is_empty())
        .then(|| rates.iter().sum::<f64>() / rates.len() as f64)
        .map_or_else(|| "-".to_string(), |h| format!("{h:.4}"));
    let mean = |pick: fn(Outcome) -> u32, arm: fn(&Row) -> Option<Outcome>| {
        let vals: Vec<u32> = rows.iter().filter_map(|r| arm(r).map(pick)).collect();
        if vals.is_empty() {
            None
        } else {
            Some(vals.iter().sum::<u32>() as f64 / vals.len() as f64)
        }
    };
    let depth = |x: Option<f64>| x.map_or_else(|| "-".to_string(), |v| format!("{v:.2}"));
    let changed: Vec<bool> = rows.iter().filter_map(Row::changed).collect();
    let share = if changed.is_empty() {
        "-".to_string()
    } else {
        let k = changed.iter().filter(|&&c| c).count();
        format!(
            "{k}/{} ({:.3})",
            changed.len(),
            k as f64 / changed.len() as f64
        )
    };
    println!(
        "summary S={sims}: roots={} mean_h={mean_h} mean_depth_off={} mean_depth_on={} changed={share}",
        rows.len(),
        depth(mean(|o| o.max_depth, |r| r.off)),
        depth(mean(|o| o.max_depth, |r| r.on)),
    );
}
