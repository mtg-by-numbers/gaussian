//! The `hbot` blocker stage (HB6; a stub in HB2): on every declare-blockers
//! decision, `hbot` answers as `heuristic-v0` does today, over 10 seeds of the
//! four fixed game decks. HB6 replaces this file's assertion with its own
//! rules.

gx_alloc::install!();

#[path = "hbot/harness.rs"]
mod harness;

use gx_core::control::DecisionKind;
use harness::{compare_with_heuristic, link_fixture};

const FIXED_DECKS: &str = include_str!("fixtures/game_decks.tsv");

#[test]
fn hbot_answers_every_block_decision_as_heuristic() {
    let c = link_fixture(FIXED_DECKS);
    let mut n = 0;
    for seed in 1..=10u64 {
        n += compare_with_heuristic(&c, seed, |p| p.kind == DecisionKind::DeclareBlockers);
    }
    println!("compared {n} block decisions over seeds 1-10");
    assert!(n > 0, "no block decision in 10 seeds");
}
