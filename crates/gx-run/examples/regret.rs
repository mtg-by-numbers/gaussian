//! Regret over `pair --record` files (regret R1b):
//!
//! ```sh
//! regret FILE... --commit SHA --out target/.../regret.json [--lists DIR [--decks A,B,C,D] [--standins true]]
//!        [--judge playouts:64[:hbot]] [--playout-cap 6000] [--reference hbot|none]
//!        [--propose ARM[,ARM...]] [--seats all|0,1,..] [--rotations all|0,..]
//!        [--kinds all|priority,target,attack,block] [--every 12] [--max 12] [--salt 0]
//!        [--signals true]
//! regret reduce DOC... [--by all|kind|pick|best|key]
//! ```
//!
//! The first form plays every game again from its choices and checks it turn
//! hash by turn hash first (`gx_run::judge::walk`): the first game that
//! differs, or a record of another commit, card release or deck, ends the run
//! with exit 1, naming it, and nothing is written. Then each selected decision
//! is judged: its candidates (the recorded choice first) valued by the
//! answering seat's mean win share over `R` worlds redealt by what it may
//! know, the same worlds for every candidate, played out by the policy
//! (`hbot` unless named); the reference answer and each `--propose` search
//! arm's choice are scored by the same worlds. `--seats` lists the listed
//! arms whose seats are judged (0 is `pair`'s candidate, or its first
//! `--seats` entry). A stalled game is left out, as `pair` leaves it out.
//! It writes a `gx-regret/1` document (`gx_run::judge::doc`); the same
//! files and flags give the same bytes.
//! A game of a rotation `--rotations` leaves out is not read.
//!
//! `--signals true` (R2) adds each candidate's registered evaluator signals,
//! per seat after a settle, with the default evaluator's value there
//! (`gx_run::judge::signals`): the rows a mixer is fitted to. Without it the
//! document is what it was.
//!
//! `reduce` prints the regret by arm and group (`gx_run::judge::reduce`) with
//! 95% seed-block intervals.

gx_alloc::install!();

use std::process::ExitCode;

use gx_log::game::End;
use gx_run::judge::doc::{self, Doc};
use gx_run::judge::reduce::{self, By};
use gx_run::judge::walk::{self, KINDS, Select, Spec};
use gx_run::judge::{Playouts, Search, Searcher, signals};
use gx_run::pair::game::{self, N};
use gx_run::pair::record;

const USAGE: &str = "usage: regret FILE... --commit SHA --out PATH [--lists DIR [--decks A,B,C,D] [--standins true]] \
     [--judge playouts:R[:POLICY]] [--playout-cap N] [--reference NAME|none] [--propose ARM,...] \
     [--seats all|I,...] [--rotations all|R,...] [--kinds all|K,...] [--every N] [--max N] \
     [--salt N] [--signals true]\n       regret reduce DOC... [--by all|kind|pick|best|key]";

/// The flags that take a value.
const FLAGS: [&str; 17] = [
    "--commit",
    "--out",
    "--lists",
    "--decks",
    "--standins",
    "--judge",
    "--playout-cap",
    "--reference",
    "--propose",
    "--seats",
    "--rotations",
    "--kinds",
    "--every",
    "--max",
    "--salt",
    "--signals",
    "--by",
];

fn flag<'a>(argv: &'a [String], f: &str) -> Option<&'a str> {
    argv.iter()
        .position(|a| a == f)
        .and_then(|i| argv.get(i + 1))
        .map(String::as_str)
}

/// The arguments that are neither a flag nor a flag's value.
fn plain(argv: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut k = 0;
    while let Some(a) = argv.get(k) {
        if FLAGS.contains(&a.as_str()) {
            k += 2;
        } else {
            out.push(a.clone());
            k += 1;
        }
    }
    out
}

fn number<T: std::str::FromStr>(f: &str, v: &str) -> Result<T, String> {
    v.parse().map_err(|_| format!("{f} {v}: not a count"))
}

/// A bit mask over `names` from `all` or a comma list of names or indices.
fn mask(f: &str, v: &str, names: &[&str]) -> Result<u8, String> {
    if v == "all" {
        return Ok(((1u16 << names.len()) - 1) as u8);
    }
    let mut m = 0u8;
    for part in v.split(',') {
        let at = names
            .iter()
            .position(|n| *n == part)
            .or_else(|| part.parse().ok().filter(|&i: &usize| i < names.len()))
            .ok_or_else(|| format!("{f} {v}: {part} is not one of {names:?}"))?;
        m |= 1 << at;
    }
    Ok(m)
}

/// `playouts:R[:POLICY]`.
fn judge_of(v: &str) -> Result<(u32, &str), String> {
    let mut parts = v.split(':');
    let (Some("playouts"), Some(r)) = (parts.next(), parts.next()) else {
        return Err(format!("--judge {v}: playouts:R[:POLICY]"));
    };
    let r: u32 = number("--judge", r)?;
    Ok((r.max(1), parts.next().unwrap_or("hbot")))
}

fn select(argv: &[String]) -> Result<Select, String> {
    let d = Select::default();
    let get =
        |f: &str, names: &[&str], dflt: u8| flag(argv, f).map_or(Ok(dflt), |v| mask(f, v, names));
    let seats = ["0", "1", "2", "3"];
    Ok(Select {
        seats: get("--seats", &seats, d.seats)?,
        rotations: get("--rotations", &seats, d.rotations)?,
        kinds: get("--kinds", &KINDS, d.kinds)?,
        every: flag(argv, "--every").map_or(Ok(d.every), |v| number("--every", v))?,
        max: flag(argv, "--max").map_or(Ok(d.max), |v| number("--max", v))?,
    })
}

/// `--lists DIR [--decks A,B,C,D] [--standins true]`, else the fixed decks.
fn tables(argv: &[String]) -> Result<game::Tables, String> {
    let Some(dir) = flag(argv, "--lists") else {
        return game::fixed();
    };
    let decks = flag(argv, "--decks").map(game::parse_decks).transpose()?;
    let standins = flag(argv, "--standins") == Some("true");
    game::lists(dir.as_ref(), decks.as_deref(), standins)
}

fn judge(argv: &[String]) -> Result<String, String> {
    let commit = flag(argv, "--commit").ok_or("--commit SHA is required")?;
    let out = flag(argv, "--out").ok_or(USAGE)?;
    if !std::path::Path::new(out)
        .components()
        .any(|c| c.as_os_str() == "target")
    {
        return Err(format!("--out {out}: a result file lives under target/"));
    }
    let files = plain(argv);
    if files.is_empty() {
        return Err(USAGE.to_owned());
    }
    let t = tables(argv)?;
    let (worlds, policy) = judge_of(flag(argv, "--judge").unwrap_or("playouts:64"))?;
    let reference = match flag(argv, "--reference").unwrap_or("hbot") {
        "none" => None,
        name => Some(name),
    };
    let cap = flag(argv, "--playout-cap").map_or(Ok(6000), |v| number("--playout-cap", v))?;
    let spec = Spec {
        playouts: Playouts {
            policy,
            worlds,
            cap,
        },
        reference,
        salt: flag(argv, "--salt").map_or(Ok(0), |v| number("--salt", v))?,
        signals: flag(argv, "--signals") == Some("true"),
    };
    // A name the registry lacks is refused here, not as rows without worlds.
    gx_run::judge::seats(policy, &t, 0)?;
    if let Some(r) = reference {
        gx_run::judge::seats(r, &t, 0)?;
    }
    let propose: Vec<Search> = match flag(argv, "--propose") {
        Some(v) => v.split(',').map(Search::of).collect::<Result<_, _>>()?,
        None => Vec::new(),
    };
    let mut searchers: Vec<Searcher<'_>> = propose.iter().map(|s| Searcher::new(s, &t)).collect();
    let sel = select(argv)?;
    let names: Vec<&str> = propose.iter().map(|s| s.name.as_str()).collect();
    let mut d = Doc {
        commit: commit.to_owned(),
        files: files.clone(),
        judge: format!(
            "playouts:{worlds}:{policy} cap {cap}, reference {}, propose [{}], salt {}",
            reference.unwrap_or("none"),
            names.join(","),
            spec.salt
        ),
        select: format!("{sel:?}"),
        signals: if spec.signals {
            signals::names().map(str::to_owned).to_vec()
        } else {
            Vec::new()
        },
        ..Doc::default()
    };
    for file in &files {
        let bytes = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
        let r = gx_log::game::read(&bytes).map_err(|e| format!("{file}: refused, {e:?}"))?;
        record::check(&r.header, &t, commit).map_err(|e| format!("{file}: refused, {e:?}"))?;
        for g in &r.games {
            if sel.rotations & (1 << g.rotation) == 0 {
                continue;
            }
            if g.end == End::Stalled {
                d.stalled += 1;
                continue;
            }
            let mut rows = Vec::new();
            walk::walk(&t, &r.header, g, &sel, &spec, &mut searchers, &mut rows)
                .map_err(|e| format!("{file}: {e}"))?;
            d.games += 1;
            for mut row in rows {
                let label = &r.header.arms[usize::from(row.arm) % N];
                let at = d.arms.iter().position(|a| a == label).unwrap_or_else(|| {
                    d.arms.push(label.clone());
                    d.arms.len() - 1
                });
                row.arm = at as u8;
                d.rows.push(row);
            }
        }
    }
    if let Some(dir) = std::path::Path::new(out).parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{out}: {e}"))?;
    }
    std::fs::write(out, doc::write(&d)).map_err(|e| format!("{out}: {e}"))?;
    Ok(format!(
        "regret: {} games ({} stalled, left out), {} points -> {out}",
        d.games,
        d.stalled,
        d.rows.len()
    ))
}

fn reduce(argv: &[String]) -> Result<String, String> {
    let by = flag(argv, "--by").unwrap_or("kind");
    let by = By::of(by).ok_or_else(|| format!("--by {by}: all, kind, pick, best or key"))?;
    let mut docs = Vec::new();
    for path in plain(argv) {
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
        docs.push(doc::read(&text).map_err(|e| format!("{path}: {e}"))?);
    }
    if docs.is_empty() {
        return Err(USAGE.to_owned());
    }
    Ok(reduce::table(&docs, by))
}

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let r = match argv.first().map(String::as_str) {
        Some("reduce") => reduce(&argv[1..]),
        _ => judge(&argv),
    };
    match r {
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
