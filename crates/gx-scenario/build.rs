//! Generates the mutant group registry `mutant.rs` includes (tools/gen/mutant_groups.py)
//! into `GX_GEN_MUTANT_GROUPS`: a scan of `src/run/engine/mutant/` in `mutant/ORDER` order.

use std::path::PathBuf;
use std::process::Command;

const DIR: &str = "src/run/engine/mutant";

fn main() {
    let manifest =
        PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR")).join("mutant_groups.rs");
    let script = manifest.join("../../tools/gen/mutant_groups.py");
    println!("cargo:rerun-if-changed={}", script.display());
    println!("cargo:rerun-if-changed={}", manifest.join(DIR).display());
    let order = format!("{DIR}/ORDER");
    let status = Command::new("python3")
        .arg(&script)
        .arg("--pkg")
        .arg(&manifest)
        .args(["--dir", DIR, "--order", &order, "--out"])
        .arg(&out)
        .status()
        .unwrap_or_else(|e| panic!("python3 {}: {e}", script.display()));
    assert!(status.success(), "{} failed: {status}", script.display());
    println!("cargo:rustc-env=GX_GEN_MUTANT_GROUPS={}", out.display());
}
