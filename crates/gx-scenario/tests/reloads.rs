//! Every scenario again, its game saved and loaded after the setup and after every action
//! (docs/hld/12-state-blob.md; `gx_scenario::run::reloads`): it passes as it does without that, and at
//! each load the loaded game is the played one: the same save, the same views, the same question with
//! the same list, and the same board after an answer. A debug build only. The scenarios are played in
//! [`PARTS`] parts, each a target of its own (`shards` in BUILD.bazel).

gx_alloc::install!();

use gx_scenario::ledger;
use gx_scenario::run::reloads::{self, Seen, Spoil};
use gx_scenario::run::{self, CoreEngine, Outcome, RunResult};
use std::path::{Path, PathBuf};

/// How many parts play the scenarios: one test each.
const PARTS: usize = 3;

/// The scenarios of part `n`.
fn files_of(root: &Path, n: usize) -> Vec<PathBuf> {
    let all = run::files(root).into_iter().enumerate();
    all.filter(|(i, _)| i % PARTS == n)
        .map(|(_, p)| p)
        .collect()
}

fn play(root: &Path, files: &[PathBuf], spoil: Option<Spoil>) -> Vec<(RunResult, Seen)> {
    let inputs = ledger::inputs(root).expect("ledger inputs");
    run::par_map(files, run::threads(), |path| {
        reloads::checked(spoil, || {
            run::run_file(root, path, &inputs.pin, &mut CoreEngine::new())
        })
    })
}

/// Together the parts play each scenario once.
#[test]
fn the_parts_together_play_each_scenario_once() {
    let root = ledger::root().expect("repo root");
    let mut played: Vec<_> = (0..PARTS).flat_map(|n| files_of(&root, n)).collect();
    let mut all = run::files(&root);
    played.sort();
    all.sort();
    assert!(all.len() > 1000 && played == all);
}

#[test]
fn a_loaded_game_is_the_played_one_shard_a() {
    part(0);
}

#[test]
fn a_loaded_game_is_the_played_one_shard_b() {
    part(1);
}

#[test]
fn a_loaded_game_is_the_played_one_shard_c() {
    part(2);
}

/// Plays part `n`.
fn part(n: usize) {
    if !cfg!(debug_assertions) {
        return eprintln!("reloads: SKIP: a debug build only, part {n}");
    }
    let root = ledger::root().expect("repo root");
    let files = files_of(&root, n);
    let (mut wrong, mut loads, mut answers) = (Vec::new(), 0, 0);
    for (r, seen) in play(&root, &files, None) {
        if r.outcome != Outcome::Pass {
            wrong.push(format!("{}: {:?}", r.path, r.outcome));
        }
        wrong.extend(seen.found.iter().take(3).map(|w| format!("{}: {w}", r.path)));
        loads += seen.loads;
        answers += seen.answers;
    }
    println!("reloads: {} scenarios, {loads} loads, {answers} answers given in both games", files.len());
    assert!(loads > 1000 && answers > loads, "nothing compared");
    assert!(wrong.is_empty(), "{} lines\n{}", wrong.len(), wrong.join("\n"));
}

/// CR 601.3 (#7806): a board with >8 distinct static play permissions saves and
/// reloads cleanly after setup and after every action.
#[test]
fn nine_play_permissions_roundtrips_save_and_load() {
    if !cfg!(debug_assertions) {
        return eprintln!("reloads: SKIP: a debug build only");
    }
    let root = ledger::root().expect("repo root");
    let path = root.join("scenarios/611/a-real-seat-with-nine-play-permissions-does-not-stall.scn");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let (r, seen) = reloads::checked(None, || {
        run::run_file(&root, &path, &inputs.pin, &mut CoreEngine::new())
    });
    assert_eq!(r.outcome, Outcome::Pass, "{}: {:?}", r.path, r.outcome);
    assert!(seen.loads > 0, "expected reload checks");
    assert!(seen.found.is_empty(), "{:?}", seen.found);
}

/// The checks see a wrong load, whichever part of it is wrong.
#[test]
fn a_wrong_load_is_seen() {
    if !cfg!(debug_assertions) {
        return eprintln!("reloads: SKIP: a debug build only");
    }
    let root = ledger::root().expect("repo root");
    let mut files = run::files(&root);
    files.retain(|p| p.to_string_lossy().contains("scenarios/709/"));
    let seen = |how| {
        let runs = play(&root, &files, how);
        runs.iter().filter(|(_, s)| !s.found.is_empty()).count()
    };
    assert_eq!(seen(None), 0);
    for how in [Spoil::Store, Spoil::Views] {
        let n = seen(Some(how));
        println!("reloads: {how:?}: seen in {n} of {} scenarios", files.len());
        assert!(n > 0, "{how:?} goes unseen");
    }
}
