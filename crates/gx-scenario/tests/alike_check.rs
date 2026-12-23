//! No wrong engine is a copy of another: every pair that fails the same scenarios on
//! the same first facts is listed in `scenarios/alike.txt` with a reason, and every
//! listed pair still is one (docs/hld/16-scenarios.md, One id per kill; `gx-ledger --alike`).

gx_alloc::install!();

use gx_scenario::ledger::{self, alike};
use gx_scenario::run;

/// One run of every wrong engine over the corpus (about the cost of `gx-ledger`), a
/// Bazel shard of its own for its four threads (`BUILD.bazel`, `shard_cpus`).
#[test]
fn no_wrong_engine_is_an_unlisted_copy_of_another_shard_a() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let results = run::run_real_par(&root, &inputs.pin);
    let (wrongs, pairs) = alike::scan(&root, &inputs.pin, &results);
    let ran: usize = wrongs.iter().map(|w| w.ran.len()).sum();
    println!(
        "alike: {} scenarios, {} wrong engines, {ran} runs, {} alike pairs",
        results.len(),
        wrongs.len(),
        pairs.len()
    );
    let (listed, mut problems) = alike::read_listed(&root);
    let (open, stale) = alike::unlisted(&wrongs, &pairs, &listed);
    problems.extend(stale);
    problems.extend(alike::lines(&wrongs, &open).into_iter().map(|l| {
        format!("alike, not listed in {} (members, fails, scenario, fact, names): {l}", alike::FILE)
    }));
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}
