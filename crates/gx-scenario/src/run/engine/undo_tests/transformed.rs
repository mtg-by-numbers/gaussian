//! Undo, fork, save and load of what is a transformed permanent: a token copy with its back face up, a
//! permanent that is a copy, and a land played by its back face (CR 701.27h, 707.8a, 712.9). The games
//! are the scenario files'.

use super::*;

#[test]
fn a_transformed_permanent_is_undone_saved_and_loaded() {
    for game in [
        "701/a-real-token-copy-of-a-turned-permanent-is-transformed-until-it-turns",
        "701/a-real-permanent-is-transformed-by-its-own-face-whatever-it-copies",
        "701/a-real-count-of-transformed-permanents-has-a-land-played-by-its-back-face",
        "701/a-real-land-played-by-its-back-face-enters-transformed",
    ] {
        each_action_undone_and_forked(game);
    }
}
