//! `gx-vizier`: gaussian's adapter for the engine-neutral compliance corpus,
//! protocol version 2 ([docs/compliance.md](../../../docs/compliance.md)).
//!
//! ```sh
//! gx-vizier capabilities      # one JSON object
//! gx-vizier run < case.mtg    # one observation or diagnostic; the exit status is the case's code
//! gx-vizier batch             # the persistent transport on stdin and stdout
//! ```
//!
//! Real cards need the pinned card-data release, as every `oracle` scenario
//! does (`GX_ORACLE_DIR`, `tools/cards/fetch.sh`). The capabilities report
//! the corpus pin's release names; `GX_VIZIER_RULES` and `GX_VIZIER_ORACLE`
//! override them.

gx_alloc::install!(root);

use gx_oracle::vizier::{Code, frame};
use std::io::{self, Read, Write};
use std::process::ExitCode;

fn main() -> ExitCode {
    let cmd = std::env::args().nth(1).unwrap_or_default();
    let mut out = io::stdout().lock();
    match cmd.as_str() {
        "capabilities" => {
            let _ = writeln!(out, "{}", gx_scenario::vizier::capabilities());
            ExitCode::SUCCESS
        }
        "run" => {
            let mut src = Vec::new();
            if io::stdin()
                .lock()
                .take(1 << 20 | 1)
                .read_to_end(&mut src)
                .is_err()
            {
                return ExitCode::from(Code::Fault as u8);
            }
            let (code, bytes) = gx_scenario::vizier::answer(&src);
            let _ = out.write_all(&bytes);
            ExitCode::from(code as u8)
        }
        "batch" => {
            let mut input = io::stdin().lock();
            match frame::serve(
                &mut input,
                &mut out,
                &gx_scenario::vizier::capabilities(),
                gx_scenario::vizier::answer,
            ) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("gx-vizier batch: {e}");
                    ExitCode::from(Code::Fault as u8)
                }
            }
        }
        other => {
            eprintln!("gx-vizier: unknown command {other:?}: capabilities, run or batch");
            ExitCode::from(Code::Unsupported as u8)
        }
    }
}
