//! What the long runs under a directory are doing now (issue #4359):
//!
//! ```sh
//! live DIR|FILE.live.json [--json] [--all]
//! ```
//!
//! One row per worker, the slowest first, from the `<out>.live.json` files
//! `pair` and `play` write while they run (`gx_run::live_query`). A game whose
//! time since its last transition is far over its run's longest finished
//! decision is flagged `SLOW`, with its seed and command. `--all` also lists
//! finished runs.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match gx_run::live_query::run(&args) {
        Ok(text) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("live: {e}");
            ExitCode::from(2)
        }
    }
}
