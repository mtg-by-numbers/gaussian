//! Undo, fork, save and load while a trigger that counts the creatures of an attack by whom they
//! attack waits and some of them leave (`gx-core::act::lki::left`; CR 608.2h, 508.6). The games are the
//! scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn what_a_departed_attacker_attacked_is_undone_saved_and_loaded() {
    for name in [
        "608/two-attackers-that-left-were-still-attacking-you",
        "608/an-attacker-that-died-attacked-you-so-its-controller-draws-nothing",
        "608/an-attacker-that-left-was-attacking-your-planeswalker-that-left-after-it",
        "608/an-opponents-only-attacker-is-gone-and-they-attacked-you-still",
        "608/attackers-of-your-battle-did-not-attack-you-one-of-them-gone",
        "508/an-attacker-removed-from-combat-attacked-you-all-the-same",
    ] {
        each_action_undone_and_forked(name);
    }
}
