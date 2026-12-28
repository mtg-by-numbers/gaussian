//! Every scenario again, and at each question each player leaves the game, one at a time, on copies of it (CR
//! 104.3a, 800.4a; docs/hld/16-scenarios.md): what is asked next has an answer, and the game takes
//! it. A question whose objects left with that player is over. With priority each special action that
//! is offered is taken, on a copy too: none leaves the game as it was, to be offered again. A debug build only.

gx_alloc::install!();

use gx_core::control::monitor::LIVE;
use gx_scenario::ledger;
use gx_scenario::run::{self, CoreEngine, trials};

/// Two made-up permanents skip every step of their controllers' opponents. With those two players
/// left no turn has a step, so nobody ever decides anything: no question to look at, and no end.
const ENDLESS: &str = "800/a-choice-outlives-its-decider.scn";

#[test]
fn no_question_is_stuck_when_a_player_leaves_and_no_special_action_does_nothing() {
    if !LIVE {
        return eprintln!("leaves: SKIP: a debug build only");
    }
    let only = std::env::var("GX_LEAVES_ONLY").unwrap_or_default();
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let mut files = run::files(&root);
    files.retain(|p| p.to_string_lossy().contains(&only));
    files.retain(|p| !p.ends_with(ENDLESS));
    let done = run::par_map(&files, run::threads(), |path| {
        let play = || run::run_file(&root, path, &inputs.pin, &mut CoreEngine::new());
        let (r, n, wrong) = trials::leaves(play);
        (r.path, n, wrong)
    });
    let left: u64 = done.iter().map(|d| d.1).sum();
    println!("leaves: {} scenarios, {left} times a player left or took a special action", files.len());
    assert!(left > 1000 || !only.is_empty(), "too few questions: {left}");
    let wrong = done.iter().flat_map(|(p, _, w)| w.iter().map(move |w| format!("{p}: {w}")));
    let wrong: Vec<String> = wrong.collect();
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
}
