//! `gx-bench <bench> <n> [seats]`: runs one bench's setup, then its measured
//! body `n` times, and prints `bench=<name> seats=<s> n=<n> allocs=<a>
//! bytes=<b>`. `gx-bench --list` prints `name seats per waiting unit`, one
//! bench per line, tab-separated; `gx-bench --sizes` prints `seats store
//! derived scratch` bytes per layout (14 "Flow: one batch measurement").

gx_alloc::install!();

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--list") {
        for b in gx_bench::suite::all() {
            println!(
                "{}\t{}\t{}\t{}\t{}",
                b.name, b.seats, b.per, b.waiting, b.unit
            );
        }
        return ExitCode::SUCCESS;
    }
    if args.first().map(String::as_str) == Some("--sizes") {
        use gx_bench::transition::{n4, n8};
        for (seats, store, derived, scratch) in [n4::SIZES, n8::SIZES] {
            println!("{seats}\t{store}\t{derived}\t{scratch}");
        }
        return ExitCode::SUCCESS;
    }
    let (Some(name), Some(n)) = (
        args.first(),
        args.get(1).and_then(|n| n.parse::<u64>().ok()),
    ) else {
        eprintln!("usage: gx-bench <bench> <n> [seats] | --list");
        return ExitCode::from(2);
    };
    let seats = args.get(2).and_then(|s| s.parse::<u8>().ok()).unwrap_or(4);
    let Some(b) = gx_bench::suite::find(name, seats) else {
        eprintln!("gx-bench: no bench {name} at {seats} seats");
        return ExitCode::from(2);
    };
    match (b.run)(n) {
        Ok(r) => {
            println!(
                "bench={name} seats={seats} n={n} allocs={} bytes={} work={}",
                r.allocs, r.bytes, r.work
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!(
                "gx-bench: {name} at {seats} seats failed at {}: {}",
                e.at, e.what
            );
            ExitCode::FAILURE
        }
    }
}
