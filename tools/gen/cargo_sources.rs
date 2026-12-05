// Shared by the build.rs of each crate whose source list is generated (gx-compile,
// gx-front): runs tools/gen/sources.py with python3 into OUT_DIR and sets
// GX_GEN_SOURCES for `include!(env!("GX_GEN_SOURCES"))`. Bazel does the same through
// `gx_sources` in tools/gen/gen.bzl. Generated code is never committed.

use std::path::PathBuf;
use std::process::Command;

/// Writes `$OUT_DIR/sources.rs` for the crate at `CARGO_MANIFEST_DIR`. `args` are
/// sources.py's `--scan`, `--also`, `--exclude` and `--base` arguments, paths relative
/// to the crate; `watch` lists the paths whose change reruns the script.
fn generate_sources(args: &[&str], watch: &[&str]) {
    let manifest =
        PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR")).join("sources.rs");
    let script = manifest.join("../../tools/gen/sources.py");
    println!("cargo:rerun-if-changed={}", script.display());
    for w in watch {
        println!("cargo:rerun-if-changed={}", manifest.join(w).display());
    }
    let status = Command::new("python3")
        .arg(&script)
        .arg("--pkg")
        .arg(&manifest)
        .args(args)
        .arg("--out")
        .arg(&out)
        .status()
        .unwrap_or_else(|e| panic!("python3 {}: {e}", script.display()));
    assert!(status.success(), "{} failed: {status}", script.display());
    println!("cargo:rustc-env=GX_GEN_SOURCES={}", out.display());
}
