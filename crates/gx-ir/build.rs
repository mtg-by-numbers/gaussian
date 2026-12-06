//! Generates `IR_SOURCES` from a scan of `src/` (tools/gen/sources.py): every
//! `src/**/*.rs` file, named relative to `src`. `IR_VERSION` is a hash of them.

include!("../../tools/gen/cargo_sources.rs");

fn main() {
    generate_sources(&["--scan", "src", "--base", "src"], &["src"]);
}
