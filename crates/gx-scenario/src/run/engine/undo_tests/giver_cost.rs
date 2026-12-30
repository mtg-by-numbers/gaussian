//! Undo, fork, save and load while artifacts are sacrificed for a number of their own (CR 601.2b), and while the cards exiled to craft a
//! permanent go with it (CR 702.167c). The games are the scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn a_number_of_artifacts_taken_as_a_cost_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "107/a-real-artifact-gives-a-player-three-mana-for-each-artifact-sacrificed",
    );
}

#[test]
fn the_cards_that_crafted_a_permanent_are_undone_saved_and_loaded() {
    for name in [
        "702/a-real-golem-gains-the-mana-value-of-the-card-it-was-crafted-with-and-no-other",
        "702/a-real-golem-returned-by-a-copy-of-its-craft-ability-knows-what-paid-for-it",
    ] {
        each_action_undone_and_forked(name);
    }
}
