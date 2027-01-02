//! Undo, fork, save and load as links to exiled cards end (CR 607.2a, 400.7;
//! `gx-core::control::links`). The game that is played on after an undo keeps the stamp of its last
//! check (`gx-view::derive::links_seen`), the loaded one has none and looks again: both free the same
//! rows. The games are the scenario files'.

use super::*;

#[test]
fn links_that_end_as_a_card_or_its_exiler_moves_are_undone_saved_and_loaded() {
    for name in [
        "607/a-card-that-left-exile-and-was-exiled-again-is-not-exiled-with-the-artifact",
        "607/a-real-artifact-that-came-back-has-no-card-exiled-with-it",
        "607/a-real-dinosaur-buries-a-card-exiled-with-it-and-returns-the-rest",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// An ability had from another card has a row that says whose it is; that ends with the link (CR 607.5).
#[test]
fn links_of_a_gained_ability_are_undone_saved_and_loaded() {
    for name in [
        "607/a-real-gained-exile-ability-forgets-its-cards-as-its-source-comes-back",
        "607/a-real-gained-return-ability-finds-no-card-that-left-exile-and-is-back-there",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// The exiler is gone and its ability waits on the stack: the link ends only after it.
#[test]
fn links_an_ability_on_the_stack_still_asks_for_are_undone_saved_and_loaded() {
    for name in [
        "607/a-real-artifact-destroyed-with-its-ability-on-the-stack-still-names-its-exiled-card",
        "607/two-real-exilers-of-two-players-that-leave-at-once-return-both-cards",
    ] {
        each_action_undone_and_forked(name);
    }
}
