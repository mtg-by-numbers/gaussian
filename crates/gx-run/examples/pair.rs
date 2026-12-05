//! The paired harness over the built-in policies: `cargo run --release -p
//! gx-run --example pair -- --candidate NAME --field NAME --seeds A..B --commit SHA`.

gx_alloc::install!();

use std::process::ExitCode;

use gx_policy::Policies;

fn main() -> ExitCode {
    gx_run::pair::main_with(&Policies::builtin())
}
