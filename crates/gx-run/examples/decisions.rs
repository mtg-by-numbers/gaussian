//! Faults found in random games: a decision with no option, an `Exec` error.
//!
//! ```sh
//! decisions --seeds A..B [--cap N] [--lists DIR] [--strict]
//! ```
//!
//! Report only; `--strict` ends with failure when a fault was found.

gx_alloc::install!();

use std::process::ExitCode;

use gx_run::faults;
use gx_run::pair::game;

const USAGE: &str = "usage: decisions --seeds A..B [--cap N] [--lists DIR] [--strict]";

fn run(argv: &[String]) -> Result<(String, bool), String> {
    let (mut seeds, mut cap, mut lists, mut strict) = (None, 2000u64, None, false);
    let mut it = argv.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--seeds" => seeds = it.next(),
            "--cap" => {
                cap = it.next().and_then(|v| v.parse().ok()).ok_or(USAGE)?;
            }
            "--lists" => lists = it.next(),
            "--strict" => strict = true,
            _ => return Err(USAGE.to_owned()),
        }
    }
    let (lo, hi) = seeds
        .and_then(|s| s.split_once(".."))
        .and_then(|(a, b)| Some((a.parse::<u64>().ok()?, b.parse::<u64>().ok()?)))
        .ok_or(USAGE)?;
    let t = match lists {
        Some(dir) => game::lists(dir.as_ref(), None, false)?,
        None => game::fixed()?,
    };
    let mut runs = Vec::new();
    for seed in lo..=hi {
        runs.push(faults::play(&t, seed, cap, &|_, _| {})?);
    }
    let found = runs.iter().any(|r| r.fault.is_some());
    Ok((faults::report(&runs), strict && found))
}

fn main() -> ExitCode {
    match run(&std::env::args().skip(1).collect::<Vec<_>>()) {
        Ok((out, failed)) => {
            print!("{out}");
            if failed {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
