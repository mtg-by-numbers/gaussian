//! Per-arm mistake and game-length counters over `pair --record` files:
//!
//! ```sh
//! mistakes FILE... --commit SHA [--lists DIR]
//! ```
//!
//! Replays every game (checking turn hashes), skips stalled games and prints
//! the per-arm table; files that share an arm must cover distinct seeds.

gx_alloc::install!();

use std::process::ExitCode;

use gx_log::game::End;
use gx_run::mistakes::{self, Arms};
use gx_run::pair::{game, record};

const USAGE: &str = "usage: mistakes FILE... --commit SHA [--lists DIR]";

fn run(argv: &[String]) -> Result<String, String> {
    let (mut files, mut commit, mut lists) = (Vec::new(), None, None);
    let mut it = argv.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--commit" => commit = it.next(),
            "--lists" => lists = it.next(),
            _ => files.push(a),
        }
    }
    let (Some(commit), false) = (commit, files.is_empty()) else {
        return Err(USAGE.to_owned());
    };
    let t = match lists {
        Some(dir) => game::lists(dir.as_ref(), None, false)?,
        None => game::fixed()?,
    };
    let (mut games, mut stalled, mut arms) = (0u64, 0u64, Arms::new());
    for file in files {
        let bytes = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
        let r = gx_log::game::read(&bytes).map_err(|e| format!("{file}: refused, {e:?}"))?;
        record::check(&r.header, &t, commit).map_err(|e| format!("{file}: refused, {e:?}"))?;
        for g in r.games.iter().filter(|g| g.end != End::Stalled) {
            record::replay(&t, &r.header, g).map_err(|e| format!("{file}: {e}"))?;
            let counts = mistakes::count(&t, &r.header, g).map_err(|e| format!("{file}: {e}"))?;
            mistakes::record_game(&mut arms, &r.header, g, &counts);
            games += 1;
        }
        stalled += r.games.iter().filter(|g| g.end == End::Stalled).count() as u64;
    }
    Ok(format!(
        "mistakes: {games} games ({stalled} stalled, left out), {} arms\n{}",
        arms.len(),
        mistakes::table(&arms)
    ))
}

fn main() -> ExitCode {
    match run(&std::env::args().skip(1).collect::<Vec<_>>()) {
        Ok(out) => {
            print!("{out}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
