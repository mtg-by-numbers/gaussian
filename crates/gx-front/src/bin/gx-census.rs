//! `gx-census --release DIR --out DIR`: folds the release's whole pool once
//! and writes the shared census into `--out` under fixed names (`lowered.jsonl`,
//! `lowered.idx`, `verdicts.tsv`, `key.txt`), for every data test of a release
//! to read instead of deriving the table for itself.
//!
//! The Bazel `genrule` `//crates/gx-front:census_table` (`tools/build/card_data.bzl`)
//! runs it once per (release digest, `gx-front` sources). Exit status 0 when
//! every file landed; 1 with the reason on stderr otherwise (a wrong release is
//! an error, never a skip).
//!
//! ```sh
//! .bin/bazelisk build //crates/gx-front:census_table
//! cargo run -p gx-front --bin gx-census -- --release "$GX_ORACLE_DIR" --out .spike/census
//! ```

use gx_front::{lower, ogram};
use std::path::PathBuf;
use std::process::ExitCode;

fn usage() -> String {
    "usage: gx-census --release DIR --out DIR".to_owned()
}

fn parse(args: &[String]) -> Result<(PathBuf, PathBuf), String> {
    let (mut release, mut out) = (None, None);
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--release" => release = Some(PathBuf::from(it.next().ok_or(usage())?)),
            "--out" => out = Some(PathBuf::from(it.next().ok_or(usage())?)),
            _ => return Err(format!("unknown argument {arg}: {}", usage())),
        }
    }
    match (release, out) {
        (Some(release), Some(out)) => Ok((release, out)),
        _ => Err(usage()),
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let (release, out) = parse(args)?;
    let rel = ogram::Release::open(&release)
        .map_err(|e| format!("release {}: {e:?}", release.display()))?;
    lower::census_into(&rel, &out).map_err(|e| format!("census into {}: {e:?}", out.display()))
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
