//! The paired harness over the built-in policies: `cargo run --release -p
//! gx-run --bin pair -- --candidate NAME --field NAME --seeds A..B --commit SHA`.

use std::process::ExitCode;

use gx_policy::Policies;

// Counts the engine's allocations under `--count-allocs`: unarmed, it only forwards.
gx_alloc::install!(root);

fn main() -> ExitCode {
    gx_run::pair::main_with(&Policies::builtin())
}
