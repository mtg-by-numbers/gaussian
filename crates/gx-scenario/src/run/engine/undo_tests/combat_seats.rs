//! Undo, fork, save and load around the record of combat damage to a player (CR 510.1b): a full attack in a
//! game where no card asks for it, and a game with a card that does. The games are the scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn combat_damage_is_undone_saved_and_loaded_with_and_without_its_record() {
    for name in [
        "510/a-hundred-and-sixty-attackers-all-deal-their-damage",
        "120/a-real-spell-counts-the-creatures-that-dealt-combat-damage-to-a-player",
    ] {
        each_action_undone_and_forked(name);
    }
}
