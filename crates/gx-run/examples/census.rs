//! The behaviour census of `pair --record` files (nets G2):
//!
//! ```sh
//! census FILE... --commit SHA [--lists DIR [--decks A,B,C,D] [--standins true]] --out target/.../census.json
//! census reduce CENSUS.json... [--diff ARM_A ARM_B] [--detail]
//! ```
//!
//! The first form plays every game again from its choices and checks it turn
//! hash by turn hash (`gx_run::pair::census::count`); the first that differs,
//! or a record of another commit, card release or deck, ends the run with
//! exit 1, naming it. It writes a `gx-census/1` document
//! (`gx_run::pair::census_doc`): one block per seed and arm label. A stalled
//! game is left out, as `pair` leaves it out.
//!
//! `reduce` prints the table: each rate per arm with its 95% block interval
//! (`pair::stats::estimate`, the t interval), and with `--diff` the paired
//! difference `A - B` over the seeds both arms read. Exit 1 when a document
//! counts a settle point whose pool from events differs from the store's.

gx_alloc::install!();

use std::collections::BTreeMap;
use std::process::ExitCode;

use gx_log::game::End;
use gx_run::pair::census_doc::{self, Block, Doc};
use gx_run::pair::game::{self, N};
use gx_run::pair::{census, record};

fn flag<'a>(argv: &'a [String], f: &str) -> Option<&'a String> {
    argv.iter()
        .position(|a| a == f)
        .and_then(|i| argv.get(i + 1))
}

/// The arguments that are neither a flag nor a flag's value.
fn plain(argv: &[String], pairs: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    let mut k = 0;
    while let Some(a) = argv.get(k) {
        k += match a.as_str() {
            "--diff" => 3,
            "--detail" => 1,
            f if pairs.contains(&f) => 2,
            _ => {
                out.push(a.clone());
                1
            }
        };
    }
    out
}

fn count(argv: &[String]) -> Result<String, String> {
    let usage = "usage: census FILE... --commit SHA [--lists DIR [--decks A,B,C,D] [--standins true]] --out PATH";
    let commit = flag(argv, "--commit").ok_or("--commit SHA is required")?;
    let out = flag(argv, "--out").ok_or(usage)?;
    if !std::path::Path::new(out)
        .components()
        .any(|c| c.as_os_str() == "target")
    {
        return Err(format!("--out {out}: a result file lives under target/"));
    }
    let files = plain(
        argv,
        &["--commit", "--out", "--lists", "--decks", "--standins"],
    );
    if files.is_empty() {
        return Err(usage.to_owned());
    }
    let t = match flag(argv, "--lists") {
        Some(dir) => game::lists(
            dir.as_ref(),
            flag(argv, "--decks")
                .map(|d| game::parse_decks(d))
                .transpose()?
                .as_deref(),
            flag(argv, "--standins").is_some_and(|s| s == "true"),
        )?,
        None => game::fixed()?,
    };
    let mut doc = Doc {
        commit: commit.clone(),
        files: files.clone(),
        ..Doc::default()
    };
    let mut blocks: BTreeMap<(u64, usize, String), Block> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    for file in &files {
        let bytes = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
        let r = gx_log::game::read(&bytes).map_err(|e| format!("{file}: refused, {e:?}"))?;
        record::check(&r.header, &t, commit).map_err(|e| format!("{file}: refused, {e:?}"))?;
        for g in &r.games {
            let counted = census::count(&t, &r.header, g).map_err(|e| format!("{file}: {e}"))?;
            if g.end == End::Stalled {
                doc.stalled += 1;
                continue;
            }
            doc.games += 1;
            for (s, c) in counted.into_iter().enumerate() {
                let label = &r.header.arms[(s + N - usize::from(g.rotation)) % N];
                if !order.contains(label) {
                    order.push(label.clone());
                }
                let at = order.iter().position(|a| a == label).unwrap_or(0);
                let b = blocks.entry((g.seed, at, label.clone())).or_default();
                b.seed = g.seed;
                b.arm = label.clone();
                b.seat_games += 1;
                for (key, n) in c {
                    *b.counts.entry(key).or_insert(0) += n;
                }
            }
        }
    }
    doc.blocks = blocks.into_values().collect();
    if let Some(dir) = std::path::Path::new(out).parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{out}: {e}"))?;
    }
    std::fs::write(out, census_doc::write(&doc)).map_err(|e| format!("{out}: {e}"))?;
    Ok(format!(
        "census: {} games ({} stalled, left out), {} blocks -> {out}",
        doc.games,
        doc.stalled,
        doc.blocks.len()
    ))
}

fn reduce(argv: &[String]) -> Result<String, String> {
    let mut docs = Vec::new();
    for path in plain(argv, &[]) {
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
        let d = census_doc::read(&text).map_err(|e| format!("{path}: {e}"))?;
        let stem = std::path::Path::new(&path)
            .file_stem()
            .map_or_else(|| path.clone(), |s| s.to_string_lossy().into_owned());
        docs.push((stem, d));
    }
    if docs.is_empty() {
        return Err("usage: census reduce CENSUS.json... [--diff A B] [--detail]".to_owned());
    }
    let (arms, checks) = census_doc::arms(&docs);
    let diff = match argv.iter().position(|a| a == "--diff") {
        Some(i) => {
            let (a, b) = (argv.get(i + 1), argv.get(i + 2));
            let (Some(a), Some(b)) = (a, b) else {
                return Err("--diff ARM_A ARM_B".to_owned());
            };
            if !arms.contains_key(a) || !arms.contains_key(b) {
                let names: Vec<&String> = arms.keys().collect();
                return Err(format!("--diff: the arms are {names:?}"));
            }
            Some((a.as_str(), b.as_str()))
        }
        None => None,
    };
    let mut out = census_doc::table(&arms, diff);
    if argv.iter().any(|a| a == "--detail") {
        out.push('\n');
        out.push_str(&census_doc::detail(&arms));
    }
    if checks > 0 {
        return Err(format!(
            "{out}\n{checks} settle points where the pool counted from events differs from the store's"
        ));
    }
    Ok(out)
}

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let r = match argv.first().map(String::as_str) {
        Some("reduce") => reduce(&argv[1..]),
        _ => count(&argv),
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
