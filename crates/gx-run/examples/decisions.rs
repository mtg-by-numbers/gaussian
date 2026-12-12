//! Faults found in random games: a decision with no option, an `Exec` error.
//!
//! ```sh
//! decisions --seeds A..B [--cap N] [--lists DIR] [--strict]
//! ```
//!
//! Report only; `--strict` ends with failure when a fault was found. A `--lists` directory with
//! more than four lists goes through them four at a time, in file-name order; each table is
//! named in the output (`table K: stems`) before its faults and counts.

gx_alloc::install!();

use std::fmt::Write as _;
use std::path::Path;
use std::process::ExitCode;

use gx_run::faults;
use gx_run::pair::game;

/// One table of a run: its name line (none for the fixed decks) and its tables or why not.
type Named = (Option<String>, Result<game::Tables, String>);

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
    let tables: Vec<Named> = match lists {
        Some(dir) => grouped(Path::new(dir))?,
        None => vec![(None, Ok(game::fixed()?))],
    };
    let (mut out, mut found) = (String::new(), false);
    for (name, t) in &tables {
        let t = match t {
            Ok(t) => t,
            Err(e) => {
                let _ = writeln!(out, "{}: SKIP, {e}", name.as_deref().unwrap_or("table"));
                continue;
            }
        };
        let mut runs = Vec::new();
        for seed in lo..=hi {
            runs.push(faults::play(t, seed, cap, &|_, _| {})?);
        }
        found |= runs.iter().any(|r| r.fault.is_some());
        if let Some(n) = name {
            out.push_str(n);
            out.push('\n');
        }
        out.push_str(&faults::report(&runs));
    }
    Ok((out, strict && found))
}

/// The tables of `dir`: with exactly four lists, one (unnamed, as before); with more, every four
/// in file-name order, each named `table K: stems`. A rest of fewer than four is left out.
fn grouped(dir: &Path) -> Result<Vec<Named>, String> {
    let bad = |e: std::io::Error| format!("{}: {e}", dir.display());
    let mut stems = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(bad)? {
        let name = entry.map_err(bad)?.file_name();
        if let Some(stem) = name.to_str().and_then(|n| n.strip_suffix(".ids.tsv")) {
            stems.push(stem.to_owned());
        }
    }
    stems.sort();
    if stems.len() <= 4 {
        return Ok(vec![(None, Ok(game::lists(dir, None, false)?))]);
    }
    if stems.len() % 4 != 0 {
        eprintln!(
            "decisions: {} list(s) left out: tables take 4 at a time",
            stems.len() % 4
        );
    }
    let mut out = Vec::new();
    for (k, four) in stems.as_chunks::<4>().0.iter().enumerate() {
        let t = game::lists(dir, Some(&four[..]), false);
        out.push((Some(format!("table {k}: {}", four.join(" "))), t));
    }
    Ok(out)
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
