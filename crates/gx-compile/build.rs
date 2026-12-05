//! Generates `COMPILE_SOURCES` from a scan of `src/` (tools/gen/sources.py).

include!("../../tools/gen/cargo_sources.rs");

fn main() {
    generate_sources(
        &["--scan", "src", "--base", "src", "--exclude", "src/lib.rs"],
        &["src"],
    );
}
