//! A cheap strength floor for the default policy: two `Hbot` seats beat two
//! `Heuristic` seats over 40 seeded games of four fixed deck lists (the same
//! lists, seeds and bar as the `Heuristic` over `Fixed` check), and a
//! report-only run against two `Random` seats. The real decks must be present:
//! a missing release fails the test.

gx_alloc::install!();

#[path = "hbot/harness.rs"]
mod harness;

use gx_policy::{Baseline, Hbot, Heuristic, Random};
use harness::{N, link_fixture, play};

/// The four fixed deck lists, as in the `Heuristic` comparison.
const FIXED_DECKS: &str = include_str!("fixtures/policy_decks.tsv");

/// Seats `r` and `r + 1` (mod 4) are the hbot's: seeds rotate them.
fn seats(seed: u64) -> [bool; N] {
    let r = (seed % N as u64) as usize;
    core::array::from_fn(|s| s == r || s == (r + 1) % N)
}

/// Plays `seeds` of two `Hbot` against two seats of `other` over the fixed
/// decks; the wins of each side and the undecided games.
fn match_up(seeds: core::ops::RangeInclusive<u64>, other: fn() -> Baseline) -> (u32, u32, u32) {
    let c = link_fixture(FIXED_DECKS);
    let (mut h, mut f, mut undecided) = (0, 0, 0);
    for seed in seeds {
        let mask = seats(seed);
        let mut team: [Baseline; N] = core::array::from_fn(|s| {
            if mask[s] {
                Baseline::Hbot(Hbot::new())
            } else {
                other()
            }
        });
        let p = play(&c, seed, true, &mut team, &mut |_, _, _| {});
        let w: Vec<usize> = (0..N).filter(|&s| p.winners >> s & 1 == 1).collect();
        match (
            p.capped,
            w.iter().all(|&s| mask[s]),
            w.iter().all(|&s| !mask[s]),
        ) {
            (false, true, _) if !w.is_empty() => h += 1,
            (false, _, true) if !w.is_empty() => f += 1,
            _ => undecided += 1,
        }
    }
    (h, f, undecided)
}

fn heuristic() -> Baseline {
    Baseline::Heuristic(Heuristic::new())
}

fn random() -> Baseline {
    Baseline::Random(Random)
}

/// Seeds 1 to 40 in two matches of 20 (each inside the test budget); the hbot
/// seats must win more than half the decided games.
#[test]
fn two_hbot_seats_beat_two_heuristic_seats_over_40_games() {
    let (h1, f1, o1) = match_up(1..=20, heuristic);
    let (h2, f2, o2) = match_up(21..=40, heuristic);
    let (h, f, o) = (h1 + h2, f1 + f2, o1 + o2);
    println!("seeds 1-40: hbot wins {h}, heuristic wins {f}, undecided {o}");
    assert!(h > f, "the hbot seats win more than half: {h} vs {f}");
}

/// Report-only: two `Hbot` against two `Random` over seeds 1 to 20.
#[test]
fn two_hbot_seats_against_two_random_seats_report() {
    let (h, f, o) = match_up(1..=20, random);
    println!("seeds 1-20: hbot wins {h}, random wins {f}, undecided {o}");
}
