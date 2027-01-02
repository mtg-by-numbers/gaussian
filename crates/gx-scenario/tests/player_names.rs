//! `choose pN` means the player in seat N in every question whose answers are
//! players or defenders, however the question numbers them; any other question
//! refuses it. One test per question kind, over a board of the corpus.

gx_alloc::install!();

use gx_scenario::run::{self, Outcome, engine::CoreEngine};
use gx_scenario::{dsl, ledger};

/// Runs the corpus board at `path` with every line `from` written as `to`.
fn board(path: &str, from: &str, to: &str) -> Outcome {
    let root = ledger::root().expect("repo root");
    let pin = ledger::inputs(&root).expect("ledger inputs").pin;
    let text = std::fs::read_to_string(root.join(path)).expect(path);
    let line = format!("\n{from}\n");
    assert!(text.contains(&line), "{path}: no line {from:?}");
    let text = text.replace(&line, &format!("\n{to}\n"));
    run::run(&dsl::parse(&text).expect(path), &pin, &mut CoreEngine::new())
}

/// CR 508.4: a creature put onto the battlefield attacking. The attacker's own
/// seat is not on the list, so `p3` is the second entry, not the third.
const DEFENDER: &str =
    "scenarios/603/a-real-token-copy-made-for-an-attack-is-exiled-at-end-of-combat.scn";

#[test]
fn a_defender_question_takes_the_named_player() {
    assert_eq!(board(DEFENDER, "p1 choose p3", "p1 choose p3"), Outcome::Pass);
    assert_ne!(board(DEFENDER, "p1 choose p3", "p1 choose p4"), Outcome::Pass);
    assert_ne!(board(DEFENDER, "p1 choose p3", "p1 choose p1"), Outcome::Pass);
}

#[test]
fn a_question_that_is_not_about_players_refuses_a_player() {
    let got = board(DEFENDER, "p1 choose yes", "p1 choose p2");
    assert!(
        format!("{got:?}").contains("not players or defenders"),
        "{got:?}"
    );
}

/// CR 303.4f: an Aura's host may be a player.
#[test]
fn an_aura_host_question_takes_the_named_player() {
    let path = "scenarios/303/a-real-aura-put-onto-the-battlefield-enchants-the-opponent-chosen.scn";
    assert_eq!(board(path, "p1 choose p2", "p1 choose p2"), Outcome::Pass);
    assert_ne!(board(path, "p1 choose p2", "p1 choose p3"), Outcome::Pass);
}

/// CR 701.34a: players and permanents in one choice.
#[test]
fn a_choice_of_players_and_permanents_takes_the_named_player() {
    let path = "scenarios/701/proliferate-chooses-any-number-at-once.scn";
    assert_eq!(board(path, "p1 choose p2", "p1 choose p2"), Outcome::Pass);
    assert_ne!(board(path, "p1 choose p2", "p1 choose p3"), Outcome::Pass);
}

#[test]
fn a_choice_of_a_player_takes_the_named_player() {
    let path = "scenarios/102/a-real-chosen-opponent-takes-a-card-back-from-their-own-graveyard.scn";
    assert_eq!(board(path, "p1 choose p3", "p1 choose p3"), Outcome::Pass);
    assert_ne!(board(path, "p1 choose p3", "p1 choose p4"), Outcome::Pass);
}

/// CR 603.3d: a triggered ability's target.
#[test]
fn a_target_question_takes_the_named_player() {
    let path =
        "scenarios/603/a-real-trigger-shuffles-nine-cards-from-a-target-players-graveyard.scn";
    let line = "p1 choose target p2";
    assert_eq!(board(path, line, line), Outcome::Pass);
    assert_ne!(board(path, line, "p1 choose target p3"), Outcome::Pass);
}
