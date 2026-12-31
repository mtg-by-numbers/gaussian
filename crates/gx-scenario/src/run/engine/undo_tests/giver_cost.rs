//! Undo, fork, save and load while the cost of a given ability takes the object that gave it (CR 201.5a, 602.2b),
//! while artifacts are sacrificed for a number of their own (CR 601.2b), and while the cards exiled to craft a
//! permanent go with it (CR 702.167c). The games are the scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn a_giver_taken_as_a_cost_is_undone_saved_and_loaded() {
    for name in [
        "107/a-real-artifact-gives-a-player-three-mana-for-each-artifact-sacrificed",
        "201/a-real-given-ability-sacrifices-the-equipment-that-gave-it-and-no-other",
        "118/a-real-equipment-its-cost-sacrifices-is-not-given-up-for-the-mana",
        "201/a-real-token-equipment-is-sacrificed-for-the-ability-it-gave",
        "601/a-real-equipment-pays-mana-for-the-ability-that-sacrifices-it",
    ] {
        each_action_undone_and_forked(name);
    }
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
