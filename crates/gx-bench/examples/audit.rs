//! `audit [--seeds N] [--first S] [--every K] [--turns T] [--answers A] [--strict]`: see `audit/mod.rs`.

#[path = "audit/mod.rs"]
mod audit;

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    audit::cli(&args)
}
