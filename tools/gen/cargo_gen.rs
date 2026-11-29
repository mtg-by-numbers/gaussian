// Shared by the build.rs of each crate that includes generated code (gx-state,
// gx-prog, gx-blob): runs tools/gen's generators with python3 into OUT_DIR and
// sets GX_GEN_LAYOUTS (and GX_GEN_EVENTS) for `include!(env!(..))`. Bazel does
// the same through tools/gen/gen.bzl. Generated code is never committed.

use std::path::{Path, PathBuf};
use std::process::Command;

fn run(script: &Path, args: &[&Path]) {
    let status = Command::new("python3")
        .arg(script)
        .args(args)
        .status()
        .unwrap_or_else(|e| panic!("python3 {}: {e}", script.display()));
    assert!(status.success(), "{} failed: {status}", script.display());
}

fn generate(krate: &str, events: bool) {
    let manifest =
        PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let root = manifest.join("../..");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let gen_dir = root.join("tools/gen");
    let layouts = root.join("docs/hld/layouts");
    let spec = root.join("docs/hld/spec");
    for p in [
        gen_dir.join("layouts.py"),
        gen_dir.join("events.py"),
        layouts.clone(),
        spec.clone(),
    ] {
        println!("cargo:rerun-if-changed={}", p.display());
    }
    run(
        &gen_dir.join("layouts.py"),
        &[
            Path::new("--out"),
            &out,
            Path::new("--specs"),
            &layouts,
            Path::new("--crate"),
            Path::new(krate),
        ],
    );
    println!(
        "cargo:rustc-env=GX_GEN_LAYOUTS={}",
        out.join(krate).join("layouts.rs").display()
    );
    if events {
        run(
            &gen_dir.join("events.py"),
            &[Path::new("--out"), &out, Path::new("--spec"), &spec],
        );
        println!(
            "cargo:rustc-env=GX_GEN_EVENTS={}",
            out.join("gx-state/events.rs").display()
        );
    }
}
