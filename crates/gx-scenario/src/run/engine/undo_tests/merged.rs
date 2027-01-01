//! Undo, fork, save and load over a merged permanent: its patch is held by what a spell remembers of it, by a copy effect
//! that goes on, and its cards have destinations of their own (CR 608.2h, 613.2a, 731.3e). The games are the scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn what_holds_or_moves_the_cards_of_a_merged_permanent_is_undone_saved_and_loaded() {
    for name in [
        "731/a-real-sweeper-counts-a-merged-permanent-as-one-creature-destroyed",
        "608/a-real-spell-copies-the-merged-creature-it-exiled",
        "731/a-real-effect-exiles-the-card-under-a-merged-token-in-place-of-the-graveyard",
        "731/a-real-effect-exiles-a-merged-card-and-the-token-under-it",
        "613/a-real-card-merged-over-a-creature-that-is-a-copy-until-end-of-turn-stays-as-the-copy-ends",
        "613/a-real-card-merged-under-a-creature-that-is-a-copy-until-end-of-turn-stays-as-the-copy-ends",
        "613/a-real-card-merged-over-one-of-many-creatures-that-are-copies-until-end-of-turn",
        "603/a-real-face-down-merged-permanent-hears-each-card-and-commander",
    ] {
        each_action_undone_and_forked(name);
    }
}
