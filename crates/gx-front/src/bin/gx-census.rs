//! `gx-census --release DIR --out DIR [--unpinned [--pool-ids FILE]]`: folds the release's whole pool once
//! and writes the shared census into `--out` under fixed names (`lowered.jsonl`,
//! `lowered.idx`, `verdicts.tsv`, `key.txt`), for every data test of a release
//! to read instead of deriving the table for itself.
//!
//! The Bazel `genrule` `//crates/gx-front:census_table` (`tools/build/card_data.bzl`)
//! runs it once per (release digest, `gx-front` sources). Exit status 0 when
//! every file landed; 1 with the reason on stderr otherwise (a wrong release is
//! an error, never a skip).
//!
//! `--unpinned` runs the front end on a release that is not the pin (release
//! day and its rehearsal), checking the directory against its own `SHA256SUMS`
//! (`Release::open_unpinned`). It prints `gx-census: UNPINNED release <tag>` on
//! stderr and writes a `key.txt` that says so, so the output is never taken
//! for the shared census. `--pool-ids FILE` (one Oracle id per line, blank
//! lines and `#` comments skipped; with `--unpinned` only) names the pool:
//! cards before their release are legal in no format, so the pool rule would
//! drop them all.
//!
//! ```sh
//! .bin/bazelisk build //crates/gx-front:census_table
//! cargo run -p gx-front --bin gx-census -- --release "$GX_ORACLE_DIR" --out .spike/census
//! cargo run -p gx-front --bin gx-census -- --unpinned --release DIR --out OUT
//! ```

use gx_front::{lower, ogram};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::ExitCode;

fn usage() -> String {
    "usage: gx-census --release DIR --out DIR [--unpinned [--pool-ids FILE]]".to_owned()
}

struct Args {
    release: PathBuf,
    out: PathBuf,
    unpinned: bool,
    pool_ids: Option<PathBuf>,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let (mut release, mut out, mut unpinned, mut pool_ids) = (None, None, false, None);
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--release" => release = Some(PathBuf::from(it.next().ok_or(usage())?)),
            "--out" => out = Some(PathBuf::from(it.next().ok_or(usage())?)),
            "--unpinned" => unpinned = true,
            "--pool-ids" => pool_ids = Some(PathBuf::from(it.next().ok_or(usage())?)),
            _ => return Err(format!("unknown argument {arg}: {}", usage())),
        }
    }
    if pool_ids.is_some() && !unpinned {
        return Err(format!("--pool-ids needs --unpinned: {}", usage()));
    }
    match (release, out) {
        (Some(release), Some(out)) => Ok(Args {
            release,
            out,
            unpinned,
            pool_ids,
        }),
        _ => Err(usage()),
    }
}

/// The ids of `text`: one per line, blank lines and `#` comments skipped.
fn pool_ids(text: &str) -> BTreeSet<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

fn run(args: &[String]) -> Result<(), String> {
    let a = parse(args)?;
    let shown = a.release.display();
    let mut rel = if a.unpinned {
        ogram::Release::open_unpinned(&a.release)
    } else {
        ogram::Release::open(&a.release)
    }
    .map_err(|e| format!("release {shown}: {e:?}"))?;
    if a.unpinned {
        eprintln!("gx-census: UNPINNED release {}", rel.tag());
    }
    if let Some(file) = &a.pool_ids {
        let text = std::fs::read_to_string(file)
            .map_err(|e| format!("pool ids {}: {e}", file.display()))?;
        rel = rel.with_pool_ids(pool_ids(&text));
    }
    lower::census_into(&rel, &a.out).map_err(|e| format!("census into {}: {e:?}", a.out.display()))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(reason) => {
            eprintln!("gx-census: {reason}");
            ExitCode::FAILURE
        }
    }
}
