//! Undo, fork, save and load as a permanent asks for a basic land type or for odd or even as it enters, and
//! while it keeps the answer (CR 607.2d, 614.12a). The games are the scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn a_land_type_and_a_price_asked_as_a_land_enters_are_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "305/a-real-land-among-four-players-is-paid-for-and-chosen-for-by-its-own-player",
    );
}

#[test]
fn odd_chosen_as_a_creature_enters_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "702/a-real-creature-among-four-players-that-chose-odd-is-no-target-of-an-odd-spell",
    );
}
