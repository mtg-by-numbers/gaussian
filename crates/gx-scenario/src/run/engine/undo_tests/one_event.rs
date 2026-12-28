//! Undo, fork, save and load over what players discard, sacrifice and lose for one "unless", all of it
//! one event (CR 101.4, 603.10): the round of choices, taken back or loaded between two of them,
//! ends the same way. The games are the scenario files'.

use super::*;

#[test]
fn a_discard_and_a_creature_sacrificed_to_a_saga_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "101/a-creature-sacrificed-by-a-saga-does-not-see-an-earlier-players-discard",
    );
}

#[test]
fn a_discard_and_then_a_sacrifice_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "101/a-discard-is-not-seen-by-a-permanent-sacrificed-in-the-same-event",
    );
}

#[test]
fn a_sacrifice_and_then_a_discard_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "101/a-permanent-sacrificed-before-a-later-player-chose-a-discard-does-not-see-it",
    );
}

#[test]
fn a_sacrifice_for_not_discarding_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "101/a-permanent-sacrificed-for-not-discarding-does-not-see-another-players-discard",
    );
}

#[test]
fn a_discard_and_a_sacrifice_to_a_raid_ability_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "101/a-permanent-sacrificed-to-a-raid-ability-does-not-see-an-earlier-players-discard",
    );
}

#[test]
fn life_lost_beside_a_sacrifice_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "101/life-lost-is-not-seen-by-a-permanent-sacrificed-in-the-same-event",
    );
}

/// CR 903.9b: the owner's answer as their commander would be returned to their hand decides whether it was.
#[test]
fn a_commander_returned_to_hand_or_not_is_undone_saved_and_loaded() {
    for name in [
        "903/a-real-commander-that-goes-to-the-command-zone-instead-was-not-returned-to-hand",
        "903/a-real-commander-its-owner-lets-return-to-hand-was-returned",
    ] {
        each_action_undone_and_forked(name);
    }
}
