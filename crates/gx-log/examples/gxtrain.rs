//! The `gxtrain` command over a `gxtrain/1` record (`gx_log::train::inspect`):
//! `cargo run -p gx-log --example gxtrain -- inspect FILE`. Exits 1 at a
//! refusal, naming it.

gx_alloc::install!(root);

use std::process::ExitCode;

fn run(argv: &[String]) -> Result<String, String> {
    let usage = "usage: gxtrain inspect FILE";
    let (Some("inspect"), Some(path)) = (argv.first().map(String::as_str), argv.get(1)) else {
        return Err(usage.into());
    };
    let b = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    gx_log::train::inspect(&b).map_err(|e| format!("{path}: refused: {e:?}"))
}

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    match run(&argv) {
        Ok(s) => {
            println!("{}", s.trim_end());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("gxtrain: {e}");
            ExitCode::FAILURE
        }
    }
}
