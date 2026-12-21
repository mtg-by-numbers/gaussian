//! `cards --release DIR --ids FILE [--unpinned]`: what each named card needs before it plays. See `cards/mod.rs`.

#[path = "cards/mod.rs"]
mod cards;

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    cards::cli(&args)
}
