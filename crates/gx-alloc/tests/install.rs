//! Every test and bench binary runs under the checking allocator: each
//! `crates/*/tests/*.rs` and `crates/*/benches/*.rs` file starts with
//! `gx_alloc::install!();` (only comments, blank lines and inner attributes
//! before it), and `tests/main.rs`, the root that links a crate's test files
//! into one binary, with `gx_alloc::install!(root);`, which installs it.
//!
//! Design: docs/hld/14-speed-alloc.md, "Invariants and verify" and the gx-alloc
//! epic. The tree scan reads the source tree, which Cargo has and a Bazel test
//! sandbox does not (it sees only its own runfiles), so under Bazel the scan
//! is skipped and tools/gate.sh runs this file through Cargo
//! (`cargo test -p gx-alloc --test tests install::`). The rule itself is tested in both.

gx_alloc::install!();

use std::path::{Path, PathBuf};

const INSTALL: &str = "gx_alloc::install!();";
const INSTALL_ROOT: &str = "gx_alloc::install!(root);";

/// True when the first line that is not blank, a `//` comment or an inner
/// attribute (`#![...]`) is exactly `gx_alloc::install!();`.
fn starts_with_install(text: &str) -> bool {
    starts_with(text, INSTALL)
}

/// True when the first line that is not blank, a `//` comment or an inner
/// attribute is exactly `want`.
fn starts_with(text: &str, want: &str) -> bool {
    let mut in_block = false;
    for line in text.lines().map(str::trim) {
        if in_block {
            in_block = !line.contains("*/");
            continue;
        }
        if line.is_empty() || line.starts_with("//") || line.starts_with("#![") {
            continue;
        }
        if line.starts_with("/*") {
            in_block = !line.contains("*/");
            continue;
        }
        return line == want;
    }
    false
}

#[test]
fn the_rule() {
    assert!(starts_with_install("gx_alloc::install!();\nfn main() {}\n"));
    assert!(starts_with_install(
        "//! doc\n//! more\n\n#![allow(dead_code)]\n// note\ngx_alloc::install!();\n"
    ));
    assert!(starts_with_install("/* a\n b */\ngx_alloc::install!();\n"));
    assert!(!starts_with_install(""));
    assert!(!starts_with_install("//! doc only\n"));
    assert!(!starts_with_install(
        "use std::hint;\ngx_alloc::install!();\n"
    ));
    assert!(!starts_with_install(
        "// gx_alloc::install!();\n#[test]\nfn t() {}\n"
    ));
    assert!(!starts_with_install("gx_alloc::install!()\n"));
}

/// `crates/*/{tests,benches}/*.rs`, sorted.
fn binaries(crates: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(crates)
        .expect("crates dir")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    for d in dirs {
        for sub in ["tests", "benches"] {
            let Ok(rd) = std::fs::read_dir(d.join(sub)) else {
                continue;
            };
            let mut files: Vec<PathBuf> = rd
                .map(|e| e.expect("entry").path())
                .filter(|p| p.extension().is_some_and(|x| x == "rs"))
                .collect();
            files.sort();
            out.extend(files);
        }
    }
    out
}

#[test]
fn every_test_binary_installs_the_checking_allocator() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    if !crates.join("gx-alloc/Cargo.toml").is_file() {
        assert!(
            std::env::var_os("TEST_SRCDIR").is_some(),
            "no source tree at {} outside Bazel",
            crates.display()
        );
        eprintln!("install: Bazel sandbox, no source tree; tools/gate.sh runs this through Cargo");
        return;
    }
    let files = binaries(&crates);
    assert!(
        files
            .iter()
            .any(|p| p.ends_with("gx-alloc/tests/install.rs"))
    );
    let bad: Vec<String> = files
        .iter()
        .filter(|p| {
            let want = if p.ends_with("tests/main.rs") { INSTALL_ROOT } else { INSTALL };
            !starts_with(&std::fs::read_to_string(p).expect("read"), want)
        })
        .map(|p| p.display().to_string())
        .collect();
    assert!(
        bad.is_empty(),
        "these test or bench files do not start with `{INSTALL}` (`{INSTALL_ROOT}` in tests/main.rs): {bad:?}"
    );
}
