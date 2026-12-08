//! Replays a `pair --record` file and checks every turn hash:
//! `cargo run --release -p gx-run --example replay -- FILE --commit SHA
//! [--lists DIR [--decks A,B,C,D] [--standins true]]`. Exits 1 at a refusal or the first game
//! that differs, naming it.

gx_alloc::install!();

use std::process::ExitCode;

use gx_run::pair::{game, record};

fn run(argv: &[String]) -> Result<String, String> {
    let file = argv
        .first()
        .ok_or("usage: replay FILE --commit SHA [--lists DIR]")?;
    let flag = |f: &str| {
        argv.iter()
            .position(|a| a == f)
            .and_then(|i| argv.get(i + 1))
    };
    let commit = flag("--commit").ok_or("--commit SHA is required")?;
    let bytes = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    let r = gx_log::game::read(&bytes).map_err(|e| format!("{file}: refused, {e:?}"))?;
    let t = match flag("--lists") {
        Some(dir) => game::lists(
            dir.as_ref(),
            flag("--decks")
                .map(|d| game::parse_decks(d))
                .transpose()?
                .as_deref(),
            flag("--standins").is_some_and(|s| s == "true"),
        )?,
        None => game::fixed()?,
    };
    record::check(&r.header, &t, commit).map_err(|e| format!("{file}: refused, {e:?}"))?;
    let mut marks = 0;
    for g in &r.games {
        record::replay(&t, &r.header, g)?;
        marks += g.marks.len();
    }
    Ok(format!(
        "replay: {} games, {marks} turn hashes equal; torn tail {} bytes",
        r.games.len(),
        r.torn
    ))
}

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    match run(&argv) {
        Ok(line) => {
            println!("{line}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
