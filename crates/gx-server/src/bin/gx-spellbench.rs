//! `gx-spellbench`: SpellBench v2 NDJSON stdin/stdout engine server (28 §4).

#![forbid(unsafe_code)]

gx_alloc::install!(root);

use std::io;
use std::process::ExitCode;

use gx_server::spellbench::proto::{RealCatalog, Server};

const USAGE: &str = "Usage: gx-spellbench [--help | --version] (NDJSON over stdin/stdout)";

fn run() -> Result<(), String> {
    if let Some(arg) = std::env::args().nth(1) {
        match arg.as_str() {
            "-h" | "--help" => println!("{USAGE}"),
            "-V" | "--version" => {
                println!("gx-spellbench {} (spellbench/2)", env!("CARGO_PKG_VERSION"));
            }
            other => return Err(format!("unknown argument: {other}")),
        }
        return Ok(());
    }
    let mut srv = Server::new(RealCatalog::load()?);
    match srv.serve_lines(io::stdin().lock(), io::stdout().lock()) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(e) => Err(format!("io error: {e}")),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("gx-spellbench: {e}");
            ExitCode::FAILURE
        }
    }
}
