//! Undo, fork, save and load while Attractions are opened and visited, also while the roll to visit
//! waits for a payment and while a prize is claimed (CR 701.51, 701.52, 702.159, 703.4g, 718.6). The
//! games are the scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn attractions_are_undone_saved_and_loaded() {
    for name in [
        "701/a-real-spell-opens-two-attractions-one-after-the-other",
        "701/a-real-attraction-visited-twice-is-one-visited",
        "702/a-real-prize-is-claimed-and-another-attraction-is-opened",
        "703/a-real-attraction-is-visited-as-the-main-phase-begins",
        "706/a-real-roll-to-visit-waits-for-a-payment",
        "718/a-real-attraction-cast-on-a-later-turn-goes-to-its-owners-junkyard",
        "718/a-real-token-copy-of-an-attraction-does-not-go-to-the-junkyard",
    ] {
        each_action_undone_and_forked(name);
    }
}

#[test]
fn multi_die_extra_roll_is_undone_saved_and_loaded() {
    for name in [
        "706/a-real-class-orders-extra-die-with-reroll-and-plus-modifier-on-two-dice",
        "706/two-real-classes-roll-two-extra-dice-on-a-roll-of-two-and-ignore-the-two-lowest",
    ] {
        each_action_undone_and_forked(name);
    }
}
