//! Undo, fork, save and load of a cast with harmonize: at the question of the creature, with the creature
//! tapped, on the stack and as the spell is exiled (CR 702.180a). The games are the scenario files'.

use super::*;

#[test]
fn a_harmonize_cast_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "702/a-real-harmonize-creature-is-tapped-and-another-is-sacrificed-for-mana",
    );
    each_action_undone_and_forked(
        "702/a-real-harmonize-spell-can-target-what-the-tapped-creature-pays-the-tax-of",
    );
    each_action_undone_and_forked("702/a-real-harmonize-spell-is-exiled-when-it-is-countered");
}
