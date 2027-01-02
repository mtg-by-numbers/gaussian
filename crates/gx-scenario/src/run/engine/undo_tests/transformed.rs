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
        "701/a-real-token-copy-of-a-turned-double-faced-copy-enters-transformed",
        "701/a-real-token-copy-of-a-turned-double-faced-copy-of-a-front-face-enters-transformed",
        "701/a-real-token-copy-of-a-turned-double-faced-copy-still-counts-after-source-dies",
        "701/a-real-token-copy-of-a-front-up-double-faced-copy-enters-front-up-and-transforms",
        "701/a-real-token-copy-of-a-turned-double-faced-copy-transforms-afterwards",
        "701/a-real-token-copy-of-a-turned-double-faced-copy-stays-when-copy-effect-ends",
        "608/a-real-token-copy-of-a-double-faced-token-that-left-as-a-copy-transforms",
        "608/a-real-token-copy-of-a-double-faced-token-that-left-as-a-copy-keeps-the-copied-face",
        "608/a-real-token-copy-of-a-one-faced-token-that-left-as-a-copy-has-one-face",
        "608/a-real-token-copy-of-a-card-that-left-as-a-copy-of-its-like-keeps-the-copied-face",
    ] {
        each_action_undone_and_forked(game);
    }
}
