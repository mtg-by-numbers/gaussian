//! `offers [--seeds N] [--first S] [--every K] [--turns T] [--budget B] [--lists DIR [--table K]]`,
//! `offers --seed S --decision D [--lists DIR --table K]` and `offers --hand`: every cast and activation a game lists is taken on a copy
//! and answered to the end. See `offers/mod.rs`.
//! `offers --under [--decisions N] [--hand [--filter|--sac]]` and the same knobs: the other
//! direction, a payable action that is not listed (#5170). See `offers/under.rs`.

#[path = "offers/mod.rs"]
mod offers;

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    offers::cli(&args)
}
