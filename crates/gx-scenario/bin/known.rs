//! `gx-known`: runs scenarios with known results from another source
//! ([docs/compliance.md](../../../docs/compliance.md), "Known results").
//!
//! ```sh
//! gx-known CASES.jsonl [--threads N]     # one JSON line per case, then the summary line
//! gx-known --compare LAST.jsonl NOW.jsonl  # every case that passed in LAST and does not in NOW; exit 1 if any
//! ```
//!
//! Real cards need the pinned card-data release, as every `oracle` scenario
//! does (`GX_ORACLE_DIR`, `tools/cards/fetch.sh`).

gx_alloc::install!(root);

use std::process::ExitCode;

fn main() -> ExitCode {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.first().map(String::as_str) == Some("--compare") {
        let read = |i: usize| a.get(i).and_then(|p| std::fs::read_to_string(p).ok());
        let (Some(last), Some(now)) = (read(1), read(2)) else {
            eprintln!("gx-known: usage: gx-known --compare LAST.jsonl NOW.jsonl");
            return ExitCode::from(2);
        };
        let rs = gx_scenario::known::regressions(&last, &now);
        print!("{}", gx_scenario::known::render(&rs));
        return ExitCode::from(u8::from(!rs.is_empty()));
    }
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
