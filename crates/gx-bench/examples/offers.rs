//! `offers [--seeds N] [--first S] [--every K] [--turns T] [--budget B] [--lists DIR [--table K]]`,
//! `offers --seed S --decision D [--lists DIR --table K]` and `offers --hand`: every cast and activation a game lists is taken on a copy
//! and answered to the end. See `offers/mod.rs`.

gx_alloc::install!();

#[path = "offers/mod.rs"]
mod offers;

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    offers::cli(&args)
}
