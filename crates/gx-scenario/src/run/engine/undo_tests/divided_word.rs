//! Undo, fork, save and load over a spell that divides an amount its target word reads as it is
//! cast, while the targets and the shares are announced and on a copy of it (CR 601.2d, 707.10c).
//! The games are the scenario files'.

use super::*;

#[test]
fn a_division_of_a_counted_amount_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "601/a-real-division-stands-when-the-creatures-counted-are-fewer",
    );
}

#[test]
fn a_copy_of_a_divided_x_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "707/a-real-copy-of-a-divided-x-spell-keeps-the-division-for-its-new-targets",
    );
}

/// The shares of a doubled divided total, taken back between the two shares and at
/// every earlier answer (CR 601.2d).
#[test]
fn the_shares_of_a_divided_spell_are_undone_saved_and_loaded() {
    each_action_undone_and_forked("601/a-real-divided-spell-shares-are-undone-one-at-a-time");
}

/// A word of "any target" past eight picks, players among them: as it is cast, divided, put on the stack by a trigger,
/// and given new targets by a copy (CR 115.4, 601.2c, 601.2d, 603.3d, 707.10c).
#[test]
fn a_word_of_any_targets_is_undone_saved_and_loaded() {
    for name in [
        "601/a-real-divided-amount-among-ten-targets-gives-each-player-their-share",
        "601/a-real-word-of-any-targets-hits-the-rest-when-one-player-has-left",
        "601/a-real-word-of-any-targets-names-three-players-after-nine-creatures",
        "603/a-real-trigger-hits-players-and-creatures-up-to-the-number-of-kicks",
        "707/a-real-copy-of-a-word-of-any-targets-changes-a-player-to-another",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// New targets that go over a total until a later one brings it back (CR 115.7d, 115.7e, 707.10c).
#[test]
fn new_targets_under_a_total_are_undone_saved_and_loaded() {
    for name in [
        "707/a-real-copy-goes-over-its-total-until-a-target-of-negative-power-brings-it-back",
        "707/a-real-copy-of-three-targets-keeps-to-their-total",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// The one target of a spell or ability, a pick of a run, changed to another (CR 115.7a).
#[test]
fn a_changed_run_pick_is_undone_saved_and_loaded() {
    for name in [
        "115/a-real-change-of-the-one-target-of-an-x-word-goes-from-a-player-to-another",
        "115/a-real-change-of-the-one-target-of-a-divided-trigger-keeps-its-share",
    ] {
        each_action_undone_and_forked(name);
    }
}
