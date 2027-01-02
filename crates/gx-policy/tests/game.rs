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

/// One baseline: the same four policies play the three seeds in a row (reset
/// between), each a real game to the end with no allocation inside `answer`,
/// and each game alone gives the game it gave as one of the three. One test
/// per baseline, each its own Bazel target (`shards` in BUILD.bazel), so no
/// target plays more than six games.
fn plays_alone_as_in_a_series(name: &str) {
    let c = load();
    let mut pols = team(name);
    let series: Vec<Played> = SEEDS.iter().map(|&s| play(&c, s, &mut pols)).collect();
    for (k, &seed) in SEEDS.iter().enumerate() {
        let p = &series[k];
        println!(
            "{name}: seed {seed}: {} decisions, ended turn {}",
            p.order.len(),
            p.turn
        );
        assert!(p.order.len() > 4, "{name}: a real game, not a stub");
        let alone = play(&c, seed, &mut team(name));
        assert_eq!(
            alone, series[k],
            "{name}: seed {seed} alone vs game {k} of 3"
        );
    }
}

#[test]
fn first_plays_alone_as_in_a_series_shard_a() {
    plays_alone_as_in_a_series("first");
}

#[test]
fn random_plays_alone_as_in_a_series_shard_b() {
    plays_alone_as_in_a_series("random");
}

#[test]
fn fixed_plays_alone_as_in_a_series_shard_c() {
    plays_alone_as_in_a_series("fixed");
}

#[test]
fn fixed_commander_plays_alone_as_in_a_series_shard_d() {
    plays_alone_as_in_a_series("fixed-commander");
}

#[test]
fn heuristic_plays_alone_as_in_a_series_shard_e() {
    plays_alone_as_in_a_series("heuristic");
}

#[test]
fn coverage_plays_alone_as_in_a_series_shard_f() {
    plays_alone_as_in_a_series("coverage");
}

/// Every registered baseline has its own test above; `hbot` is Experimental
/// and has its own series in `tests/hbot*.rs`, not a full game of the picker
/// decks.
#[test]
fn every_baseline_has_a_series_test() {
    assert_eq!(
        names(),
        &[
            "first",
            "random",
            "fixed",
            "fixed-commander",
            "heuristic",
            "hbot",
            "hbot-v1",
            "hbot-v3",
            "coverage"
        ]
    );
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
