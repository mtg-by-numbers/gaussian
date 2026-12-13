//! `gx-known`: runs scenarios with known results from another source
//! ([docs/compliance.md](../../../docs/compliance.md), "Known results").
//!
//! ```sh
//! gx-known CASES.jsonl [--threads N]   # one JSON line per case, then the summary line
//! ```
//!
//! Real cards need the pinned card-data release, as every `oracle` scenario
//! does (`GX_ORACLE_DIR`, `tools/cards/fetch.sh`).

gx_alloc::install!(root);

use std::process::ExitCode;

fn main() -> ExitCode {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let threads = a
        .iter()
        .position(|x| x == "--threads")
        .and_then(|i| a.get(i + 1))
        .and_then(|n| n.parse().ok())
        .unwrap_or(4);
    let Some(src) = a.first().and_then(|p| std::fs::read_to_string(p).ok()) else {
        eprintln!("gx-known: usage: gx-known CASES.jsonl [--threads N]");
        return ExitCode::from(2);
    };
    print!(
        "{}",
        gx_scenario::known::report(&gx_scenario::known::run_lines(&src, threads))
    );
    ExitCode::SUCCESS
}
