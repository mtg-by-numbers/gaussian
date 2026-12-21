//! The stage that stops each named card, whatever its legality: a card before its release is
//! legal in no format, so the census pool leaves it out and no census counts it (#6647).
//!
//! ```sh
//! cards --release DIR --ids FILE [--unpinned]
//! ```
//!
//! `FILE` holds one Oracle id per line (blank lines and `#` comments skipped); the ids are the
//! pool of this run (`Release::with_pool_ids`). One line per id on stdout, in id order:
//!
//! ```text
//! <oracle id> TAB supported
//! <oracle id> TAB lower TAB <refusal word> [TAB <refusal word>...]
//! <oracle id> TAB compile TAB <the producer's reason>
//! <oracle id> TAB absent
//! ```
//!
//! `lower`: the front end refuses the card, with the words the census prints. `compile`: it
//! lowers and the producer real games use (`RealBook::of`) refuses it; each card is compiled as
//! a program of its own, so a card that names another card is judged without it. `absent`: the
//! release has no face for the id. `--unpinned` opens a release that is not the pin against its
//! own `SHA256SUMS` (it must be of the pinned schema version). Exit status 0 when every line
//! was written, 1 with the reason on stderr otherwise, 2 on a usage error.

use gx_bench::real::RealBook;
use gx_front::lower::{self, Lowered, Verdicts};
use gx_front::ogram::Release;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage: cards --release DIR --ids FILE [--unpinned]";

/// What stops a card.
#[derive(Debug, PartialEq, Eq)]
pub enum Stage {
    /// It lowers and compiles.
    Supported,
    /// The front end refuses it, with these words.
    Lower(Vec<String>),
    /// It lowers; the producer refuses it for this reason.
    Compile(String),
    /// The release has no face for it.
    Absent,
}

/// The ids of `text`: one per line, blank lines and `#` comments skipped.
pub fn ids(text: &str) -> BTreeSet<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

/// The stage of `id` given the run's verdicts and lowered cards (in Oracle-id order).
pub fn stage(id: &str, verdicts: &Verdicts, cards: &[Lowered]) -> Stage {
    match verdicts.get(id) {
        None => Stage::Absent,
        Some(words) if !words.is_empty() => Stage::Lower(words.clone()),
        Some(_) => match cards.binary_search_by(|l| l.oracle_id.as_str().cmp(id)) {
            Ok(i) => match RealBook::of(&[&cards[i]]) {
                Ok(_) => Stage::Supported,
                Err(reason) => Stage::Compile(reason),
            },
            Err(_) => Stage::Absent,
        },
    }
}

/// One output line, without the newline.
pub fn line(id: &str, s: &Stage) -> String {
    match s {
        Stage::Supported => format!("{id}\tsupported"),
        Stage::Lower(words) => format!("{id}\tlower\t{}", words.join("\t")),
        Stage::Compile(reason) => format!("{id}\tcompile\t{}", reason.replace(['\t', '\n'], " ")),
        Stage::Absent => format!("{id}\tabsent"),
    }
}

/// Every id's stage, in id order.
pub fn report(rel: Release, ids: &BTreeSet<String>) -> Result<Vec<(String, Stage)>, String> {
    let rel = rel.with_pool_ids(ids.clone());
    let run = lower::census_with_tokens_shared(&rel).map_err(|e| format!("{e:?}"))?;
    Ok(ids
        .iter()
        .map(|id| (id.clone(), stage(id, &run.verdicts, &run.cards)))
        .collect())
}

fn run(dir: &Path, file: &Path, unpinned: bool) -> Result<(), String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let rel = if unpinned {
        Release::open_unpinned(dir)
    } else {
        Release::open(dir)
    }
    .map_err(|e| format!("release {}: {e:?}", dir.display()))?;
    for (id, s) in report(rel, &ids(&text))? {
        println!("{}", line(&id, &s));
    }
    Ok(())
}

pub fn cli(args: &[String]) -> ExitCode {
    let (mut dir, mut file, mut unpinned) = (None, None, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--release" => dir = it.next().map(PathBuf::from),
            "--ids" => file = it.next().map(PathBuf::from),
            "--unpinned" => unpinned = true,
            _ => {
                eprintln!("cards: unknown argument {a}: {USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    let (Some(dir), Some(file)) = (dir, file) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    match run(&dir, &file, unpinned) {
        Ok(()) => ExitCode::SUCCESS,
        Err(reason) => {
            eprintln!("cards: {reason}");
            ExitCode::FAILURE
        }
    }
}
