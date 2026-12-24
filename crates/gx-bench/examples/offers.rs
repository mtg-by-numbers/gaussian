//! `offers [--seeds N] [--first S] [--every K] [--turns T] [--budget B] [--lists DIR [--table K]]`,
//! `offers --seed S --decision D [--lists DIR --table K]` and `offers --hand`: every cast and activation a game lists is taken on a copy
//! and answered to the end. See `offers/mod.rs`.
//! `offers --under [--decisions N] [--hand [--filter|--sac]]` and the same knobs: the other
//! direction, a payable action that is not listed (#5170). See `offers/under.rs`.
//! `offers --boards [--first S] [--seeds N] [--min] [--strict] [--taps|--herd|--hands] [--windows [--judged]]`, `offers --board "BF;HAND;GY;LIFE"`
//! and `offers --boards-corpus [--per K]`: both directions on seeded boards. See `offers/boards.rs`.
//! `offers --boards --answers`: listed answers that change nothing (#6705). See `offers/answers.rs`.
//! `--memo` with `--boards`: a search enters each position once.
//! `offers --boards --listed` and `offers --listed-diff BASE HEAD`: what two heads list. See
//! `offers/listed.rs`.

#[path = "offers/mod.rs"]
mod offers;

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    offers::boards::listed::cli(&args).unwrap_or_else(|| offers::cli(&args))
}
