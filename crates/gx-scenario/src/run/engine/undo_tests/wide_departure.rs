//! Undo, fork, save and load while more objects leave at once than one list holds, each of them the
//! object of an ability on the stack (CR 608.2h).

use super::each_action_undone_and_forked;

#[test]
fn many_creatures_that_leave_at_once_are_undone_saved_and_loaded() {
    for name in [
        "608/sixty-five-creatures-that-leave-at-once-are-each-known-to-their-ability",
        "608/sixty-five-creatures-that-leave-at-once-are-each-known-to-two-abilities",
        "800/a-player-with-ninety-waiting-triggers-concedes",
    ] {
        each_action_undone_and_forked(name);
    }
}
