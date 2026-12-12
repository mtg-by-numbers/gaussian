//! `play RUNFILE.toml [--workers N] [--resume] [--soak-dir DIR]` and `play --check RUNFILE.toml...`:
//! batched four-seat play from a TOML run file. See `play/mod.rs`.

// The soak counts allocations in the play loop, which needs the checking allocator.
gx_alloc::install!(root);

#[path = "play/mod.rs"]
mod play;

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    play::cli(&args)
}
