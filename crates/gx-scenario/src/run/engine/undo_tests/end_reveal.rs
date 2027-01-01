//! Undo, fork, save and load as the game ends and what lies face down is revealed (CR 708.9). The games
//! are the scenario files'.

use super::*;

#[test]
fn the_end_of_a_game_with_face_down_cards_is_undone_saved_and_loaded() {
    for board in [
        "708/the-end-of-the-game-shows-what-lies-face-down",
        "708/a-player-who-leaves-and-so-ends-the-game-shows-what-lies-face-down",
    ] {
        each_action_undone_and_forked(board);
    }
}
