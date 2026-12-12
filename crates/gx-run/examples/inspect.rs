//! Opens a recorded `gxgame/1` game at a decision and prints it:
//!
//! ```sh
//! inspect FILE [--commit SHA] [--game I] [--at K|turn:T|end] [--step N]
//!         [--choose I,J,..] [--rows N] [--check] [--game-seats S] [--lists DIR [--decks A,B,C,D] [--standins true]]
//! ```
//!
//! Prints the record's summary, the turn-hash check up to the position, the
//! state and the options there. `--step N` goes N recorded decisions on;
//! `--choose` then answers with those option indexes instead (off the record,
//! so nothing is compared after it); `--check` replays the whole game against
//! its turn hashes. A record of another commit opens as unverified: the check
//! line says which turn first differs. Exits 1 at a refusal.

gx_alloc::install!();

use std::process::ExitCode;

use gx_log::game::Refused;
use gx_run::inspect::{self, At};
use gx_run::pair::{game, record};

const USAGE: &str = "usage: inspect FILE [--commit SHA] [--game I] [--at K|turn:T|end] \
[--step N] [--choose I,J,..] [--rows N] [--check] [--game-seats S] [--lists DIR [--decks A,B,C,D] [--standins true]]";

fn run(argv: &[String]) -> Result<String, String> {
    let file = argv.first().filter(|a| !a.starts_with("--")).ok_or(USAGE)?;
    let flag = |f: &str| {
        argv.iter()
            .position(|a| a == f)
            .and_then(|i| argv.get(i + 1))
    };
    let num = |f: &str, d: usize| -> Result<usize, String> {
        flag(f).map_or(Ok(d), |s| {
            s.parse().map_err(|_| format!("{f} {s}: want a number"))
        })
    };
    let bytes = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    let r = gx_log::game::read(&bytes).map_err(|e| format!("{file}: RECORD_REFUSED, {e:?}"))?;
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
    let t = match flag("--game-seats") {
        Some(k) => t.with_seats(
            k.parse()
                .map_err(|_| format!("--game-seats {k}: want a number"))?,
        )?,
        None => t,
    };
    let commit = flag("--commit").map_or(r.header.commit.as_str(), String::as_str);
    let verified = match record::check(&r.header, &t, commit) {
        Ok(()) => "verified".to_owned(),
        Err(Refused::Commit { record, ours }) => {
            format!("unverified: recorded at {record}, asked as {ours}")
        }
        Err(e) => return Err(format!("{file}: RECORD_REFUSED, {e:?}")),
    };
    let n = num("--game", 0)?;
    let g = r.games.get(n).ok_or(format!(
        "{file}: game {n}: PAST_END, the record has {} games",
        r.games.len()
    ))?;
    let at = flag("--at")
        .map_or(Ok(At::Decision(0)), |s| At::parse(s))?
        .resolve(g)?;
    let at = at + num("--step", 0)? as u64;
    let rows = num("--rows", 40)?.min(200);
    let (mut live, ck) = inspect::open(&t, &r.header, g, at)?;
    let mut out = format!(
        "{file}: game {n} of {}, seed {} rotation {}, {} decisions, ends {:?}; {verified}\n{}\n",
        r.games.len(),
        g.seed,
        g.rotation,
        g.choices.len(),
        g.end,
        ck.line()
    );
    if flag("--check").is_some() && at < g.choices.len() as u64 {
        let (_, all) = inspect::open(&t, &r.header, g, g.choices.len() as u64)?;
        out += &format!("whole game: {}\n", all.line());
    }
    if let Some(picks) = flag("--choose") {
        let picks: Vec<u16> = picks
            .split(',')
            .map(|p| {
                p.parse()
                    .map_err(|_| format!("--choose {picks}: want indexes"))
            })
            .collect::<Result<_, _>>()?;
        inspect::choose(&t, &mut live, &picks)?;
        out += &format!("off the record: answered {picks:?}\n");
    }
    out += &inspect::summary(&mut live, &t);
    out += "\n";
    out += &inspect::state(&mut live, &t);
    out += &inspect::options(&mut live, &t, rows);
    Ok(out)
}

fn main() -> ExitCode {
    match run(&std::env::args().skip(1).collect::<Vec<_>>()) {
        Ok(out) => {
            println!("{out}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
