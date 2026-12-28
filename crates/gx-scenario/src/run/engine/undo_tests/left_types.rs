//! Undo, fork, save and load between the moment the first of two targets leaves and the resolution that
//! reads the creature types it last had (`gx-core::act::left_types`; CR 608.2h). The games are the
//! scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn the_types_a_target_last_had_are_undone_saved_and_loaded() {
    for name in [
        "608/a-target-that-left-shares-only-the-types-it-last-had",
        "608/a-second-target-that-left-shares-only-the-types-it-last-had",
        "608/a-target-that-left-with-a-given-type-still-shares-it",
        "608/a-card-that-came-back-and-left-again-has-the-types-of-each-object",
        "608/the-first-of-two-targets-is-returned-though-the-second-left",
        "608/a-creature-that-died-with-no-creature-type-shares-none",
        "707/a-copy-reads-the-types-its-gone-target-last-had",
        "707/a-copy-changes-its-gone-target-only-to-one-its-other-goes-with",
    ] {
        each_action_undone_and_forked(name);
    }
}
