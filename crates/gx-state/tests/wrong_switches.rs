//! A switch that makes the engine play wrong on purpose (`toggle::on`, `mutant::on`) proves nothing until something
//! turns it on: every one read in a crate's sources is named by a wrong engine of `gx-scenario` or by a test.
//!
//! Design: [16-scenarios.md](../../../docs/hld/16-scenarios.md).

gx_alloc::install!();

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The crates' directory: beside this crate under Cargo; under Bazel in the runfiles, where `CRATE_SRC_FILES` and
/// `CRATE_TEST_SOURCES` are this test's data.
fn crates_dir() -> PathBuf {
    match (
        std::env::var_os("TEST_SRCDIR"),
        std::env::var_os("TEST_WORKSPACE"),
    ) {
        (Some(s), Some(w)) => Path::new(&s).join(w).join("crates"),
        _ => Path::new(env!("CARGO_MANIFEST_DIR")).join(".."),
    }
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).expect("a source directory") {
        let p = e.expect("a directory entry").path();
        if p.is_dir() {
            if !p.ends_with("target") {
                rust_files(&p, out);
            }
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// The names `text` reads as switches, outside comments.
fn reads(text: &str) -> impl Iterator<Item = &str> {
    ["toggle::on(", "mutant::on("]
        .into_iter()
        .flat_map(move |call| text.match_indices(call))
        .filter(|&(at, _)| {
            let line = text[..at].rsplit('\n').next().unwrap_or_default();
            !line.trim_start().starts_with("//")
        })
        .filter_map(|(at, call)| {
            let literal = text[at + call.len()..].trim_start().strip_prefix('"')?;
            literal.split_once('"').map(|(name, _)| name)
        })
}

#[test]
fn every_wrong_play_switch_is_turned_on_somewhere() {
    let mut files = Vec::new();
    rust_files(&crates_dir(), &mut files);
    // What turns a switch on: the scenario runner (its wrong engines and unit tests), a test and a source's test module.
    let (mut read, mut turned) = (BTreeSet::new(), String::new());
    for f in files {
        let path = f.to_string_lossy().into_owned();
        let text = std::fs::read_to_string(&f).expect("a source file");
        if path.contains("/tests/") || path.contains("gx-scenario/src/run/") {
            turned.push_str(&text);
            continue;
        }
        let (code, tests) = text.split_at(text.find("#[cfg(test)]").unwrap_or(text.len()));
        read.extend(reads(code).map(str::to_owned));
        turned.push_str(tests);
    }
    assert!(read.len() > 4000, "only {} switches found", read.len());
    let unturned: Vec<&String> = read
        .iter()
        .filter(|n| !turned.contains(&["\"", n, "\""].concat()))
        .collect();
    assert!(unturned.is_empty(), "nothing turns on {unturned:?}");
}
