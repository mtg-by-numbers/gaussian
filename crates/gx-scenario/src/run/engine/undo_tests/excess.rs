//! Undo, fork, save and load over the excess damage dealt to a permanent this turn, which a link
//! row holds between two resolutions (CR 120.10). The games are the scenario files'.

use super::*;

#[test]
fn excess_damage_dealt_twice_in_a_turn_is_undone_saved_and_loaded() {
    each_action_undone_and_forked("120/a-real-second-hit-of-the-turn-counts-its-own-excess-damage");
}

#[test]
fn excess_damage_of_a_fight_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "120/a-real-fight-counts-the-excess-damage-of-the-other-creature-alone",
    );
}
