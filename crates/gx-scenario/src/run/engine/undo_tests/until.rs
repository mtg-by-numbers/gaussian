//! Undo, fork, save and load over a set exiled until its source leaves, which one record holds (CR
//! 610.3, 610.3d; `gx-core::trigger::held`). The games are the scenario files'.

use super::*;

#[test]
fn two_sets_held_until_their_sources_leave_are_undone_saved_and_loaded() {
    each_action_undone_and_forked("610/two-real-exiles-until-each-leaves-return-their-own-sets");
}

#[test]
fn a_set_that_lost_a_card_meanwhile_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "610/a-card-that-left-a-real-exile-meanwhile-does-not-come-back-with-the-rest",
    );
}
