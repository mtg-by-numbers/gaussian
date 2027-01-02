//! Undo, fork, save and load while a player picks out of a set under a rule for all the picks
//! together, which the question keeps (CR 608.2d; `gx-core::control::choose::rule`). The games are
//! the scenario files'.

use super::*;

#[test]
fn a_pick_of_different_mana_values_is_undone_saved_and_loaded() {
    each_action_undone_and_forked("608/cards-of-different-mana-values-return-one-of-each");
}

#[test]
fn a_pick_within_a_total_the_game_gives_is_undone_saved_and_loaded() {
    each_action_undone_and_forked("608/picks-stay-within-the-power-the-dying-creature-had");
}

#[test]
fn a_total_choice_built_again_after_a_departure_is_undone_saved_and_loaded() {
    each_action_undone_and_forked("610/a-total-power-choice-offers-a-card-returned-by-a-departure");
    each_action_undone_and_forked("610/a-total-choice-keeps-a-pick-made-before-a-departure");
    each_action_undone_and_forked(
        "610/a-total-choice-frees-the-share-of-a-pick-that-left-with-its-player",
    );
}
