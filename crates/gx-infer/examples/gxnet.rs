//! The `gxnet` command over a `gxnet/2` net file (`gx_infer::tool`):
//! `cargo run -p gx-infer --example gxnet -- inspect FILE | kit FILE |
//! uniform SEATS FILE [ENCODER]`. Exits 1 at a refusal, naming it.

gx_alloc::install!(root);

use std::process::ExitCode;

use gx_encode::Registry;
use gx_infer::file::Archs;

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    match gx_infer::tool::run(&argv, &Registry::builtin(), &Archs::builtin()) {
        Ok(s) => {
            println!("{}", s.trim_end());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("gxnet: {}", e.trim_end());
            ExitCode::FAILURE
        }
    }
}
