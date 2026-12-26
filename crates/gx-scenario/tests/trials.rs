//! Every scenario again, with real steps of mana abilities tried and taken back inside every listing
//! (docs/hld/05-cast-resolve.md "Automatic payment"; `gx_core::control::real`): it ends with the same
//! result and the same state as without them, and at every decision one state gives one list,
//! whether `derived` is as it was, has its memos emptied, or is built from zero. A debug build
//! only: the trials are compiled out of any other. The scenarios are played in [`PARTS`] parts, each a
//! target of its own (`shards` in BUILD.bazel).

gx_alloc::install!();

#[cfg(debug_assertions)]
use gx_core::control::real::probe::place;
#[cfg(debug_assertions)]
use gx_scenario::ledger;
#[cfg(debug_assertions)]
use gx_scenario::run::{self, CoreEngine, Outcome, RunResult, trials};

#[cfg(debug_assertions)]
type End = (RunResult, Option<Vec<u8>>);

/// How many parts play the scenarios: one test each.
#[cfg(debug_assertions)]
const PARTS: usize = 3;

/// The scenarios of part `n`.
#[cfg(debug_assertions)]
fn files_of(root: &std::path::Path, n: usize) -> Vec<std::path::PathBuf> {
    let all = run::files(root).into_iter().enumerate();
    all.filter(|(i, _)| i % PARTS == n)
        .map(|(_, p)| p)
        .collect()
}

/// Together the parts play each scenario once.
#[test]
#[cfg(debug_assertions)]
fn the_parts_together_play_each_scenario_once() {
    let root = ledger::root().expect("repo root");
    let mut played: Vec<_> = (0..PARTS).flat_map(|n| files_of(&root, n)).collect();
    let mut all = run::files(&root);
    played.sort();
    all.sort();
    assert!(all.len() > 1000 && played == all);
}

#[test]
fn trials_inside_every_listing_change_nothing_shard_a() {
    part(0);
}

#[test]
fn trials_inside_every_listing_change_nothing_shard_b() {
    part(1);
}

#[test]
fn trials_inside_every_listing_change_nothing_shard_c() {
    part(2);
}

/// Plays part `n`.
fn part(n: usize) {
    #[cfg(not(debug_assertions))]
    eprintln!("trials: SKIP: a debug build only, part {n}");
    #[cfg(debug_assertions)]
    {
        let root = ledger::root().expect("repo root");
        let inputs = ledger::inputs(&root).expect("ledger inputs");
        let files = files_of(&root, n);
        let once = |path: &std::path::PathBuf| -> End {
            let mut engine = CoreEngine::new();
            let result = run::run_file(&root, path, &inputs.pin, &mut engine);
            (result, engine.state_blob().and_then(Result::ok))
        };
        let done = run::par_map(&files, run::threads(), |path| {
            let plain = once(path);
            let (tried, seen) = trials::checked(|| once(path));
            (plain, tried, seen)
        });
        let mut wrong = Vec::new();
        let (mut lists, mut counts, mut passed) = (0, [0u64; gx_state::mutant::trial::COUNTS], 0);
        let mut made = std::collections::BTreeMap::<String, u64>::new();
        for (plain, tried, seen) in done {
            let path = &plain.0.path;
            if plain.0 != tried.0 {
                wrong.push(format!(
                    "{path}: {:?} became {:?}",
                    plain.0.outcome, tried.0.outcome
                ));
            } else if plain.1 != tried.1 {
                wrong.push(format!("{path}: the same result from another state"));
            }
            wrong.extend(seen.found.iter().take(3).map(|w| format!("{path}: {w}")));
            passed += u32::from(plain.0.outcome == Outcome::Pass);
            lists += seen.lists;
            for (why, n) in seen.compared {
                *made.entry(why).or_default() += n;
            }
            counts
                .iter_mut()
                .zip(seen.trials)
                .for_each(|(a, b)| *a += b);
        }
        println!(
            "trials: {} scenarios ({passed} pass), {lists} decisions listed, {} trials: {} done, {} asked, {} short, {} unseen, {} fail, {} far, {} stalls, {} second, {} empty",
            files.len(),
            counts[place::TRIALS],
            counts[place::DONE],
            counts[place::ASKED],
            counts[place::SHORT],
            counts[place::UNSEEN],
            counts[place::FAILS],
            counts[place::FAR],
            counts[place::STALLS],
            counts[place::SECOND],
            counts[place::EMPTY],
        );
        println!("trials: listed mana abilities made both ways (\"\"), or what a trial says: {made:?}");
        assert!(counts[place::DONE] > 1000 && lists > 1000, "nothing tried");
        assert!(
            wrong.is_empty(),
            "{} differ\n{}",
            wrong.len(),
            wrong.join("\n")
        );
    }
}

/// The checks see a trial that is taken back wrongly: whichever part of it stays behind.
#[test]
fn a_trial_taken_back_wrongly_is_seen() {
    #[cfg(not(debug_assertions))]
    eprintln!("trials: SKIP: a debug build only");
    #[cfg(debug_assertions)]
    {
        use gx_scenario::run::trials::{Wrong, go_wrong};
        let root = ledger::root().expect("repo root");
        let inputs = ledger::inputs(&root).expect("ledger inputs");
        let files: Vec<_> = run::files(&root)
            .into_iter()
            .filter(|p| p.to_string_lossy().contains("scenarios/605/"))
            .take(40)
            .collect();
        let seen = |how: Option<Wrong>| {
            let runs = run::par_map(&files, run::threads(), |path| {
                go_wrong(how);
                let one = || {
                    run::run_file(&root, path, &inputs.pin, &mut CoreEngine::new());
                };
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    trials::checked(one).1.found.len()
                }));
                go_wrong(None);
                // An assertion of the engine's own sees it too.
                r.unwrap_or(1)
            });
            runs.iter().filter(|&&n| n > 0).count()
        };
        assert_eq!(seen(None), 0);
        for how in [Wrong::KeepsControl, Wrong::RestoresAll, Wrong::KeepsAll] {
            let n = seen(Some(how));
            println!("trials: {how:?}: seen in {n} of {} scenarios", files.len());
            assert!(n > 0, "{how:?} goes unseen");
        }
    }
}
