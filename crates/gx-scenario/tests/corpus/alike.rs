//! No wrong engine is a copy of another: every pair that fails the same scenarios on
//! the same first facts is listed in `scenarios/alike.txt` with a reason, and every
//! listed pair still is one (docs/hld/16-scenarios.md, One id per kill; `gx-ledger --alike`).

use gx_scenario::ledger::alike;

use super::runs;

/// Every wrong engine over the corpus, then each suspected pair on one another's scenarios.
#[test]
fn no_wrong_engine_is_an_unlisted_copy_of_another() {
    let (root, _, results) = runs::clean();
    let (wrongs, pairs) = alike::scan_with(results, runs::shown);
    let ran: usize = wrongs.iter().map(|w| w.ran.len()).sum();
    println!(
        "alike: {} scenarios, {} wrong engines, {ran} runs, {} alike pairs",
        results.len(),
        wrongs.len(),
        pairs.len()
    );
    let (listed, mut problems) = alike::read_listed(root);
    let (open, stale) = alike::unlisted(&wrongs, &pairs, &listed);
    problems.extend(stale);
    problems.extend(alike::lines(&wrongs, &open).into_iter().map(|l| {
        format!("alike, not listed in {} (members, fails, scenario, fact, names): {l}", alike::FILE)
    }));
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}
