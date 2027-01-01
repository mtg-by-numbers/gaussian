//! Undo, redo, save and load over a creature cast by suspend (CR 702.62a, 613.7b): its haste is an effect
//! that keeps the time of the cast, goes on through phasing and ends as control is lost.

use super::each_action_undone_and_forked;

/// An older loss of all abilities, a later one, phasing out and in, and a creature that is taken and comes back.
#[test]
fn the_haste_of_suspend_is_undone_and_saved_at_each_action() {
    for name in [
        "702/an-older-loss-of-all-abilities-leaves-the-haste-of-suspend",
        "702/a-loss-of-all-abilities-after-the-cast-takes-the-haste-of-suspend",
        "702/a-suspended-creature-that-phases-out-and-in-keeps-its-haste",
        "702/a-suspended-creature-that-comes-back-to-its-player-has-lost-its-haste",
    ] {
        each_action_undone_and_forked(name);
    }
}
