//! Undo, fork, save and load over tokens that enter blocking or attacking, with the order of the effects on their
//! creation still open (CR 509.4, 616.1f, 508.4). The games are the scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn tokens_that_enter_in_combat_are_undone_saved_and_loaded() {
    for name in [
        "616/a-real-extra-token-chosen-before-many-more-leaves-every-copy-blocking-its-attacker",
        "616/a-real-extra-token-chosen-after-many-more-leaves-every-copy-blocking-its-attacker",
        "509/each-real-attacker-is-blocked-by-a-token-that-copies-it",
        "508/a-real-horn-makes-an-attacking-token-as-large-as-the-greatest-other-attacker",
        "614/each-opponent-makes-a-real-copy-and-only-the-makers-own-line-doubles-it",
        "701/a-real-hit-by-two-gives-that-player-one-token-that-is-goaded-in-every-later-turn",
    ] {
        each_action_undone_and_forked(name);
    }
}
