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
