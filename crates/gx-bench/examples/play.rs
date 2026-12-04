//! `play RUNFILE.toml [--workers N] [--resume]` and `play --check RUNFILE.toml...`:
//! batched four-seat play from a TOML run file. See `play/mod.rs`.

#[path = "play/mod.rs"]
mod play;

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    play::cli(&args)
}
