//! Undo, fork, save and load over the question what a created token enters as a copy of (CR 707.5, 614.12).
//! The games are the scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn what_a_token_enters_as_a_copy_of_is_undone_saved_and_loaded() {
    for name in [
        "303/a-real-token-copy-of-an-aura-with-nothing-to-enchant-is-not-created",
        "707/a-real-token-copy-another-player-creates-is-that-players-choice",
        "707/a-real-token-copy-that-copies-a-permanent-that-copied-nothing-is-asked-again",
        "707/a-real-token-copy-that-enters-as-an-aura-chooses-its-host",
        "707/each-of-two-real-token-copies-has-the-exception-of-the-copy-it-chooses",
        "707/a-player-who-leaves-while-a-real-token-copy-asks-creates-nothing",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// Three players on a layout of four seats: the zones of the staged batch go by the layout (CR 400.1).
#[test]
fn a_token_that_asks_in_a_game_of_three_players_is_undone_saved_and_loaded() {
    for name in [
        "614/a-real-token-asks-as-it-enters-in-a-game-of-three-players",
        "614/a-real-land-is-untapped-beside-the-dragon-its-player-controls-in-a-game-of-three-players",
        "702/a-creature-that-left-with-its-owner-is-not-devoured-in-a-game-of-three-players",
    ] {
        each_action_undone_and_forked(name);
    }
}
