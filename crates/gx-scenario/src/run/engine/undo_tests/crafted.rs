//! Undo, fork, save and load while a craft announces how many materials it exiles (CR 601.2b, 702.167a), and
//! while its back face reads the cards that were exiled (CR 702.167c). The games are the scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn a_craft_with_one_or_more_is_undone_saved_and_loaded() {
    for name in [
        "118/a-real-ability-exiles-no-more-cards-than-its-mana-leaves-in-the-graveyard",
        "702/a-real-artifact-casts-one-of-the-spells-exiled-to-craft-it-at-random",
        "608/a-real-artifact-draws-and-mills-as-many-as-the-creature-given-up-had-power",
        "702/a-real-dinosaur-has-the-power-of-all-that-was-exiled-to-craft-it",
        "702/a-real-dinosaur-that-becomes-a-copy-of-another-keeps-what-it-was-crafted-with",
        "702/a-real-skeleton-has-the-size-and-the-keywords-of-what-was-exiled-to-craft-it",
    ] {
        each_action_undone_and_forked(name);
    }
}
