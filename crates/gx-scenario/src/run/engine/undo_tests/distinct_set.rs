//! Undo, fork, save and load over a count of the different card types among the cards an
//! instruction moved, which a set register holds while the players choose (CR 205.2a, 608.2c). The
//! games are the scenario files'.

use super::*;

#[test]
fn the_card_types_every_player_discarded_are_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "701/a-real-attacker-draws-for-the-card-types-every-player-discarded",
    );
}

#[test]
fn the_card_types_of_an_announced_number_of_discards_are_undone_saved_and_loaded() {
    each_action_undone_and_forked("701/a-real-discard-makes-a-token-for-each-card-type-discarded");
}
