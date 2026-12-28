//! Undo, fork, save and load with permanents that can't be turned face up, phase in or become
//! suspected (CR 101.2, 614.17, 701.60a, 702.26a, 708.7). The games are the scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn an_event_that_cant_happen_is_undone_saved_and_loaded() {
    for name in [
        "701/a-real-aura-keeps-its-creature-from-being-suspected-until-it-leaves",
        "702/a-real-token-keeps-every-permanent-phased-out-until-it-dies",
        "708/a-real-aura-keeps-a-face-down-creature-face-down-until-it-leaves",
        "708/a-real-hound-stops-its-opponents-creatures-turning-up-in-its-controllers-turn",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// CR 119.7, 611.2a: a player who can't gain life for a turn or for the rest of the game.
#[test]
fn a_ban_on_life_gain_an_effect_makes_is_undone_saved_and_loaded() {
    for name in [
        "101/a-real-enchantment-stops-its-opponents-life-gains-for-a-turn",
        "101/a-real-creature-stops-the-life-gains-of-a-player-it-damaged-for-good",
    ] {
        each_action_undone_and_forked(name);
    }
}
