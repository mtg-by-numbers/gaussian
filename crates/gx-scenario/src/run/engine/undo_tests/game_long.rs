//! Undo, fork, save and load in the middle of a turn, while a row of the turn's or the game's history is
//! written and read (CR 608.2h): a loyalty ability activated this turn, an extra turn begun this game. The
//! games are the scenario files'.

use super::*;

#[test]
fn a_loyalty_ability_activated_this_turn_is_undone_saved_and_loaded() {
    each_action_undone_and_forked("509/a-real-attack-untaps-an-attacker-after-a-loyalty-ability");
}

/// The row is written as the extra turn begins, and read in that turn and in the one after it.
#[test]
fn an_extra_turn_begun_this_game_is_undone_saved_and_loaded() {
    each_action_undone_and_forked("608/a-real-spacecraft-takes-one-extra-turn-a-game");
}

/// The row outlives the turns of every other player.
#[test]
fn an_extra_turn_of_many_turns_ago_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "608/a-real-spacecraft-remembers-an-extra-turn-of-many-turns-ago",
    );
}
