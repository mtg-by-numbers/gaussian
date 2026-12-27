//! Undo, fork, save and load over a connive of a counted number and over chosen cards shuffled
//! into a library, whose picks ask while the routine is in the middle of its steps (CR 701.50d,
//! 701.24a). The games are the scenario files'.

use super::*;

#[test]
fn a_connive_of_a_counted_number_is_undone_saved_and_loaded() {
    each_action_undone_and_forked("701/a-real-attack-connives-as-many-as-attack");
}

#[test]
fn cards_shuffled_in_and_as_many_drawn_are_undone_saved_and_loaded() {
    each_action_undone_and_forked("701/a-real-hand-shuffled-in-draws-as-many-cards");
}
