//! Generates `LOWER_SOURCES` from a scan of `src/` (tools/gen/sources.py): names
//! are relative to `src/lower`, where `cache.rs` lives. Also generates the lane
//! registry of `lower/lanes.rs` (tools/gen/lanes.py) into `GX_GEN_LANES`.

include!("../../tools/gen/cargo_sources.rs");

/// Writes `$OUT_DIR/lanes.rs` (tools/gen/lanes.py) and sets `GX_GEN_LANES`.
fn generate_lanes() {
    let dir = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("lanes.rs");
    let script = dir.join("../../tools/gen/lanes.py");
    println!("cargo:rerun-if-changed=../../tools/gen/lanes.py");
    println!("cargo:rerun-if-changed=src/lower/lanes");
    let (pkg, out) = (dir.to_str().unwrap(), out.to_str().unwrap());
    let args = ["--pkg", pkg, "--out", out, "--dir", "src/lower/lanes"];
    let mut cmd = Command::new("python3");
    cmd.arg(&script)
        .args(args)
        .args(["--order", "src/lower/lanes/ORDER"]);
    assert!(cmd.status().is_ok_and(|s| s.success()), "lanes.py failed");
    println!("cargo:rustc-env=GX_GEN_LANES={out}");
}

fn main() {
    generate_lanes();
    generate_sources(
        &[
            "--scan",
            "src",
            "--also",
            "readings.toml",
            // The lane order is semantic (first answer wins): editing it changes the key.
            "--also",
            "src/lower/lanes/ORDER",
            "--base",
            "src/lower",
            // The module list, the key's own hash, the binary and the key tests.
            "--exclude",
            "src/lib.rs",
            "--exclude",
            "src/sha256.rs",
            "--exclude",
            "src/bin",
            "--exclude",
            "src/lower/key_tests.rs",
        ],
        &["src", "readings.toml", "src/lower/lanes/ORDER"],
    );
}
