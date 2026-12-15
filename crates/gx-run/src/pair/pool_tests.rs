//! Unit and precon-pool tests for [`crate::pair::pool`] and its CLI flags.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use gx_prog::format::FormatId;

use super::game::N;
use super::pool::{DeckSchedule, DeckSplit, in_split, select_pod, select_pod_for};

#[test]
fn round_robin_visits_every_deck_equally_per_epoch_with_distinct_pods() {
    let count = 16usize; // divisible by 4 -> 4 pods per epoch
    let pods_per_epoch = count / N;
    let base_seed = 100u64;
    for epoch in 0..5u64 {
        let mut seen = vec![0usize; count];
        for slot in 0..pods_per_epoch as u64 {
            let seed = base_seed + epoch * (pods_per_epoch as u64) + slot;
            let pod = select_pod(count, DeckSchedule::RoundRobin, base_seed, 1, seed);
            // 4 distinct decks per pod.
            let uniq: BTreeSet<usize> = pod.into_iter().collect();
            assert_eq!(uniq.len(), N, "epoch {epoch} slot {slot}: {pod:?}");
            for i in pod {
                assert!(i < count);
                seen[i] += 1;
            }
        }
        assert!(
            seen.iter().all(|&c| c == 1),
            "epoch {epoch} counts not all 1: {seen:?}"
        );
    }
    // Consecutive epochs produce distinct permutations (not stuck repeating).
    let ep0: Vec<[usize; N]> = (0..pods_per_epoch as u64)
        .map(|s| select_pod(count, DeckSchedule::RoundRobin, base_seed, 1, base_seed + s))
        .collect();
    let ep1: Vec<[usize; N]> = (0..pods_per_epoch as u64)
        .map(|s| {
            select_pod(
                count,
                DeckSchedule::RoundRobin,
                base_seed,
                1,
                base_seed + pods_per_epoch as u64 + s,
            )
        })
        .collect();
    assert_ne!(ep0, ep1, "consecutive epochs should reshuffle");
}

#[test]
fn seeds_per_pod_groups_consecutive_seeds_and_random_is_distinct() {
    let count = 20usize;
    let base = 10u64;
    for sched in [DeckSchedule::Random, DeckSchedule::RoundRobin] {
        let a = select_pod(count, sched, base, 3, 10);
        let b = select_pod(count, sched, base, 3, 11);
        let c = select_pod(count, sched, base, 3, 12);
        let d = select_pod(count, sched, base, 3, 13);
        assert_eq!(a, b);
        assert_eq!(b, c);
        assert_ne!(c, d);
        for pod in [a, d] {
            let uniq: BTreeSet<usize> = pod.into_iter().collect();
            assert_eq!(uniq.len(), N, "{sched:?}: {pod:?}");
        }
    }
}

#[test]
fn train_and_eval_splits_are_disjoint_and_partition_the_pool() {
    let stems: Vec<String> = (1..=117).map(|i| format!("{i:03}")).collect();
    let holdout = 0.15;
    let all: BTreeSet<&str> = stems
        .iter()
        .filter(|s| in_split(s, DeckSplit::All, holdout))
        .map(String::as_str)
        .collect();
    let train: BTreeSet<&str> = stems
        .iter()
        .filter(|s| in_split(s, DeckSplit::Train, holdout))
        .map(String::as_str)
        .collect();
    let eval: BTreeSet<&str> = stems
        .iter()
        .filter(|s| in_split(s, DeckSplit::Eval, holdout))
        .map(String::as_str)
        .collect();

    assert_eq!(all.len(), stems.len());
    assert!(train.is_disjoint(&eval), "train and eval must be disjoint");
    let union: BTreeSet<&str> = train.union(&eval).copied().collect();
    assert_eq!(union, all, "train union eval must equal all");
    // With 117 stems and 0.15 holdout, eval should be reasonably near ~17-18.
    assert!(
        (8..=30).contains(&eval.len()),
        "unexpected eval split size: {} / {}",
        eval.len(),
        stems.len()
    );
}

#[test]
fn deck_pool_flag_validation_and_defaults() {
    let parse = |args: &[&str]| {
        let argv: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        crate::pair::parse(&argv)
    };
    let base = [
        "--candidate",
        "hbot",
        "--field",
        "hbot",
        "--seeds",
        "1..4",
        "--commit",
        "x",
    ];
    let ok = parse(&[&base[..], &["--deck-pool", "/tmp/pool"]].concat()).expect("pool parses");
    assert_eq!(ok.deck_pool.as_deref(), Some(Path::new("/tmp/pool")));
    assert_eq!(ok.deck_schedule, DeckSchedule::RoundRobin);
    assert_eq!(ok.deck_split, DeckSplit::All);
    assert!((ok.deck_holdout - 0.15).abs() < 1e-12);
    assert_eq!(ok.seeds_per_pod, 1);

    let full = parse(
        &[
            &base[..],
            &[
                "--deck-pool",
                "/tmp/pool",
                "--deck-schedule",
                "random",
                "--deck-split",
                "train",
                "--deck-holdout",
                "0.2",
                "--seeds-per-pod",
                "4",
                "--standins",
                "true",
            ],
        ]
        .concat(),
    )
    .expect("all pool flags parse");
    assert_eq!(full.deck_schedule, DeckSchedule::Random);
    assert_eq!(full.deck_split, DeckSplit::Train);
    assert!((full.deck_holdout - 0.2).abs() < 1e-12);
    assert_eq!(full.seeds_per_pod, 4);
    assert!(full.standins);

    // 2-seat pool and --format flag validation.
    let two_args = ["--deck-pool", "/tmp/pool", "--game-seats", "2"];
    let two = parse(&[&base[..], &two_args[..]].concat()).expect("2-seat pool parses");
    assert_eq!((two.game_seats, two.format), (2, FormatId::Commander));
    let p_args = ["--format", "pauper"];
    let pauper = parse(&[&base[..], &two_args[..], &p_args[..]].concat()).expect("pauper parses");
    assert_eq!(pauper.format, FormatId::Pauper);

    // Refused combinations and invalid values.
    for bad in [
        &["--deck-pool", "d", "--lists", "l"][..],
        &["--deck-pool", "d", "--decks", "a,b,c,d"],
        &["--deck-pool", "d", "--record", "target/rec"],
        &["--deck-pool", "d", "--game-seats", "3"],
        &["--format", "pauper", "--deck-pool", "d"],
        &["--format", "pauper", "--game-seats", "3", "--lists", "l"],
        &["--format", "pauper", "--game-seats", "2"],
        &["--format", "bogus"],
        &["--deck-schedule", "random"],
        &["--deck-split", "eval"],
        &["--deck-holdout", "0.2"],
        &["--seeds-per-pod", "2"],
        &["--deck-pool", "d", "--deck-schedule", "bogus"],
        &["--deck-pool", "d", "--deck-split", "bogus"],
        &["--deck-pool", "d", "--deck-holdout", "1.0"],
        &["--deck-pool", "d", "--deck-holdout", "-0.1"],
        &["--deck-pool", "d", "--deck-holdout", "nan"],
        &["--deck-pool", "d", "--seeds-per-pod", "0"],
    ] {
        assert!(parse(&[&base[..], bad].concat()).is_err(), "{bad:?}");
    }
}

#[test]
fn two_seat_round_robin_covers_all_ordered_pairs_including_mirrors() {
    for count in [2usize, 8] {
        let total = (count * count) as u64;
        let base_seed = 50u64;
        let mut epochs = Vec::new();
        for epoch in 0..2u64 {
            let mut seen = BTreeSet::new();
            let mut seq = Vec::new();
            for slot in 0..total {
                let seed = base_seed + epoch * total + slot;
                let pod = select_pod_for(count, 2, DeckSchedule::RoundRobin, base_seed, 1, seed);
                assert_eq!(pod.len(), 2);
                assert!(pod[0] < count && pod[1] < count);
                assert!(seen.insert((pod[0], pod[1])), "duplicate pair {pod:?}");
                seq.push((pod[0], pod[1]));
            }
            assert_eq!(seen.len(), count * count);
            for d in 0..count {
                assert!(seen.contains(&(d, d)), "mirror ({d}, {d}) missing");
            }
            epochs.push(seq);
        }
        assert_ne!(epochs[0], epochs[1], "consecutive epochs should reshuffle");
    }
    for sched in [DeckSchedule::Random, DeckSchedule::RoundRobin] {
        let a = select_pod_for(8, 2, sched, 10, 3, 10);
        let b = select_pod_for(8, 2, sched, 10, 3, 12);
        assert_eq!(a, b);
    }
}

/// Integration test over the local precon pool (skips gracefully if the
/// precon cache or oracle-grammar release is absent): loads the pool and
/// verifies `--jobs 1` vs `--jobs 2` produce byte-identical `.gxtrain` files.
#[test]
fn precon_pool_jobs_1_and_jobs_2_produce_byte_identical_gxtrain() {
    let Some(home) = std::env::var_os("HOME") else {
        println!("pool: SKIP: HOME not set");
        return;
    };
    let precon_dir = PathBuf::from(home).join(".cache/gaussian/decks/precons");
    if !precon_dir.is_dir() {
        println!("pool: SKIP: {} absent", precon_dir.display());
        return;
    }
    if gx_front::ogram::default_dir().is_none() {
        println!("pool: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    }

    let dir_str = precon_dir.to_string_lossy().into_owned();
    let policies = gx_policy::Policies::builtin();
    let run_jobs = |jobs: &str, stem: &str| -> Vec<u8> {
        let out_json = format!("target/pair-tests/{stem}.json");
        let train_file = format!("target/pair-tests/{stem}.gxtrain.zst");
        let _ = std::fs::remove_file(&train_file);
        let argv: Vec<String> = [
            "--candidate",
            "search-tree-4",
            "--field",
            "search-tree-4",
            "--seeds",
            "1..2",
            "--cap",
            "200",
            "--rotations",
            "1",
            "--commit",
            "test",
            "--deck-pool",
            &dir_str,
            "--standins",
            "true",
            "--deck-schedule",
            "round-robin",
            "--deck-split",
            "eval",
            "--deck-holdout",
            "0.15",
            "--train-record",
            "target/pair-tests",
            "--train-all-seats",
            "--jobs",
            jobs,
            "--out",
            &out_json,
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        crate::pair::run(&argv, &policies).expect("deck-pool run succeeds");
        let bytes = std::fs::read(&train_file).expect("gxtrain written");
        let _ = std::fs::remove_file(&train_file);
        let _ = std::fs::remove_file(&out_json);
        bytes
    };

    let j1 = run_jobs("1", "pool-j1");
    let j2 = run_jobs("2", "pool-j2");
    assert_eq!(
        j1, j2,
        "--jobs 1 and --jobs 2 must produce identical gxtrain bytes"
    );
    let parsed = gx_log::train::read(&j1).expect("gxtrain parses cleanly");
    assert_eq!(parsed.games.len(), 2, "2 seeds * 1 rotation = 2 games");
}
