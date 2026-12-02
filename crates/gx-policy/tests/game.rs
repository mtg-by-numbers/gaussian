//! `gx-policy` over real four-seat Commander games: every baseline plays
//! three seeds to the end with zero allocations inside `answer`, one game
//! alone gives the answers it gives as the third of three, `Replay` of
//! `Random`'s answers is the same game, and the clairvoyant view differs
//! from the masked one in the hidden zones only. The release of real cards
//! must be present: a missing one fails the test.

gx_alloc::install!();

#[path = "game/harness.rs"]
mod harness;
#[path = "game/views.rs"]
mod views;

use gx_policy::{Baseline, Policy, Replay, baseline, names};
use harness::{N, Played, load, play};

/// The three seeds every game test plays.
const SEEDS: [u64; 3] = [11, 12, 13];

fn team(name: &str) -> [Baseline; N] {
    core::array::from_fn(|_| baseline(name).expect("registered"))
}

#[test]
fn each_baseline_plays_three_seeds_to_the_end_without_allocating() {
    let c = load();
    for name in names() {
        let mut pols = team(name);
        for seed in SEEDS {
            let p = play(&c, seed, &mut pols);
            println!(
                "{name}: seed {seed}: {} decisions, ended turn {}",
                p.order.len(),
                p.turn
            );
            assert!(p.order.len() > 4, "{name}: a real game, not a stub");
        }
    }
}

#[test]
fn a_game_is_the_same_alone_and_as_the_third_of_three() {
    let c = load();
    for name in names() {
        // The same four policies play three games in a row (reset between).
        let mut pols = team(name);
        let series: Vec<Played> = SEEDS.iter().map(|&s| play(&c, s, &mut pols)).collect();
        for (k, &seed) in SEEDS.iter().enumerate() {
            let alone = play(&c, seed, &mut team(name));
            assert_eq!(
                alone, series[k],
                "{name}: seed {seed} alone vs game {k} of 3"
            );
        }
    }
}

#[test]
fn replay_of_randoms_answers_replays_the_same_game() {
    let c = load();
    for seed in SEEDS {
        let first = play(&c, seed, &mut team("random"));
        let mut reps: [Replay<'_>; N] = core::array::from_fn(|s| Replay::new(&first.answers[s]));
        let again = play(&c, seed, &mut reps);
        assert_eq!(again, first, "seed {seed}: the replayed game");
        for (s, r) in reps.iter().enumerate() {
            assert!(!r.ran_out(), "seed {seed}: seat {s} ran out");
            assert_eq!(
                r.used(),
                first.answers[s].len(),
                "seed {seed}: seat {s} used all"
            );
        }
        // One answer too few: the replay runs out and says so.
        let short: [&[u16]; N] =
            core::array::from_fn(|s| &first.answers[s][..first.answers[s].len() / 2]);
        let mut cut: [Replay<'_>; N] = core::array::from_fn(|s| Replay::new(short[s]));
        let _ = play(&c, seed, &mut cut);
        assert!(
            cut.iter().any(Replay::ran_out),
            "seed {seed}: a short replay runs out"
        );
        assert!(cut.iter().all(|r| r.info().name == "replay"));
    }
}
