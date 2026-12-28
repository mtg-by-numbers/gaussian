//! Undo, fork, save and load between two passes of a process that is done again (CR 608.2, 608.2d):
//! the registers a pass emptied, and how many passes are left, come back. The games are the scenario
//! files'.

use super::*;

#[test]
fn a_process_done_again_by_choice_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "608/a-real-reveal-repeated-by-choice-costs-the-life-of-each-card-alone",
    );
}

#[test]
fn a_process_done_a_number_of_times_is_undone_saved_and_loaded() {
    each_action_undone_and_forked("608/a-real-punisher-is-done-twice-and-no-more");
}
