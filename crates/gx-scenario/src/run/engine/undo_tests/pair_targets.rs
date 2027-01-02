//! Undo, fork, save and load of a spell with two targets "controlled by different players" while the
//! second is chosen, for a copy, and as one player comes to control both (CR 601.2c, 608.2b, 707.10c).
//! The games are the scenario files'.

use super::*;

#[test]
fn two_targets_one_player_now_controls_are_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "601/two-targets-of-different-players-that-one-player-now-controls-are-both-illegal",
    );
}

#[test]
fn a_copys_new_targets_of_different_players_are_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "707/a-copys-second-target-changes-with-a-first-of-the-same-player",
    );
}

/// The frame remembers that a target was changed (CR 115.7d), at each step of the copy's picks.
#[test]
fn a_copys_changed_target_under_a_total_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "707/a-real-copy-cannot-keep-a-target-that-breaks-the-total-once-one-changed",
    );
}
