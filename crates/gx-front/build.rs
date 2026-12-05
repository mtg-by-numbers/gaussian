//! Generates `LOWER_SOURCES` from a scan of `src/` (tools/gen/sources.py): names
//! are relative to `src/lower`, where `cache.rs` lives.

include!("../../tools/gen/cargo_sources.rs");

fn main() {
    generate_sources(
        &[
            "--scan",
            "src",
            "--also",
            "readings.toml",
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
        &["src", "readings.toml"],
    );
}
